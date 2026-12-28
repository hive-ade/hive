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

use nix::NixPath;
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

impl Seen {
    /// Whether this is what was `seen` before it was renamed, which changes only when it itself
    /// last changed.
    fn moved(&self, seen: &Self) -> bool {
        let same = |a: &Self| (a.kind, a.perm, a.size, a.id, [a.times[0], a.times[1]]);
        same(self) == same(seen)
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
        let file = openat(self.there(path)?, split(path).0, READ, Mode::empty())?;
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
        let (name, temp) = (split(path).0, temp(id));
        // What the file replaced may tell of itself still, once it is gone.
        #[cfg(target_os = "macos")]
        let old = seen.and_then(|seen| self.file(path, seen).ok());
        let made = made(&folder, &temp, kept, saved)?;
        let placed = match seen {
            Some(seen) => replace(&folder, &temp, name, seen),
            None => put_new(&folder, &temp, name),
        };
        let placed = cleaned(&folder, &temp, &made, placed);
        #[cfg(target_os = "macos")]
        if let (Some(old), Ok(())) = (old, &placed)
            && let Ok(new) = openat(&folder, name, READ, Mode::empty())
        {
            crate::macos::copy_access(&old, &File::from(new));
        }
        placed
    }

    /// Removes what [`Disk::put`] or [`Disk::remove`] left beside `path` when it was stopped for
    /// good: only what is wholly in the saved files `before` or `after`. Anything else is what
    /// somebody wrote meanwhile, and stays.
    pub fn clear(&self, path: &str, id: u64, before: &Path, after: &Path) -> io::Result<()> {
        let (folder, temp) = (self.there(path)?, temp(id));
        let bytes = match stat(&folder, &temp)?.map(|seen| (seen.kind, seen.size)) {
            Some((Kind::Link, _)) => fcntl::readlinkat(&folder, temp.as_str())?.into_vec(),
            Some((Kind::File, size)) => {
                let file = File::from(openat(&folder, temp.as_str(), READ, Mode::empty())?);
                crate::git::read_limited(&mut &file, size)?
            }
            _ => return Ok(()),
        };
        let is = |saved: &Path, half: bool| {
            let saved = std::fs::read(saved);
            saved.is_ok_and(|saved| saved == bytes || half && saved.starts_with(&bytes))
        };
        if is(before, false) || is(after, true) {
            unlinkat(&folder, temp.as_str(), UnlinkatFlags::NoRemoveDir)?;
        }
        Ok(())
    }

    /// Whether something named as [`Disk::put`] and [`Disk::remove`] name what they set aside for
    /// the restore `id` is beside `path`.
    pub fn beside(&self, path: &str, id: u64) -> bool {
        let folder = self.there(path);
        folder.is_ok_and(|folder| there(&folder, &temp(id), |_| true))
    }

    /// Deletes the file or link `seen` at `path`, unless it changed since, then the folders over
    /// it that this leaves empty, as git does. It is moved aside first, as [`temp`] names it for
    /// the restore `id`.
    pub fn remove(&self, path: &str, seen: &Seen, id: u64) -> io::Result<()> {
        let (folder, name) = (self.there(path)?, split(path).0);
        let now = stat(&folder, name)?.ok_or_else(changed)?;
        same(&now, seen)?;
        take_out(&folder, name, &temp(id), seen)?;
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

fn changed() -> io::Error {
    io::Error::other(CHANGED)
}

/// Why a file is not where it was: taken out in the very moment it changed, it could not go back
/// from this name.
#[derive(Debug)]
struct Left(String);

impl std::fmt::Display for Left {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{CHANGED}, and is now beside it as {}", self.0)
    }
}

impl std::error::Error for Left {}

pub(super) fn left(temp: &str) -> io::Error {
    io::Error::other(Left(temp.to_owned()))
}

/// Whether `err`, of [`Disk::put`] or [`Disk::remove`], tells of a file changed all the same: it is
/// no longer in its place.
pub(super) fn is_left(err: &io::Error) -> bool {
    err.get_ref().is_some_and(|inner| inner.is::<Left>())
}

/// Removes `temp` of `folder` while it is still what Hive `made`, once that was `placed`, or not:
/// by that name there may be what it replaced, or what another program wrote into it while it was
/// in place, which `placed` then tells of.
pub(super) fn cleaned(
    folder: &OwnedFd,
    temp: &str,
    made: &Seen,
    placed: io::Result<()>,
) -> io::Result<()> {
    if there(folder, temp, |now| now.moved(made)) {
        let _ = unlinkat(folder, temp, UnlinkatFlags::NoRemoveDir);
    }
    match placed {
        Err(err) if !is_left(&err) && there(folder, temp, |_| true) => Err(io::Error::other(
            format!("{err}; another change to it is beside it as {temp}"),
        )),
        placed => placed,
    }
}

/// Puts `temp`, new in `folder`, in the place of `name`, unless that is not what was `seen`. The
/// two are swapped, and what comes out is looked at again: what was written between the check
/// and the swap goes back.
fn replace(folder: &OwnedFd, temp: &str, name: &str, seen: &Seen) -> io::Result<()> {
    let now = stat(folder, name)?.ok_or_else(changed)?;
    same(&now, seen)?;
    let swap = || renamed(folder, temp, name, SWAP);
    swapped(folder, (temp, name), seen, swap(), swap)
}

/// The rest of [`replace`], once `temp` and `name` are swapped, or not (`swap`); `back` swaps them
/// again.
// ponytail: a program that still writes through a file it had open loses that. Without a swap
// (some network volumes) so does one that writes after the check.
pub(super) fn swapped(
    folder: &OwnedFd,
    (temp, name): (&str, &str),
    seen: &Seen,
    swap: nix::Result<()>,
    back: impl FnOnce() -> nix::Result<()>,
) -> io::Result<()> {
    match swap {
        Ok(()) => {}
        Err(Errno::ENOENT) => return Err(changed()),
        Err(_) => return Ok(renameat(folder, temp, folder, name)?),
    }
    if there(folder, temp, |out| out.moved(seen)) {
        // It is replaced, whatever happens to it now.
        let _ = unlinkat(folder, temp, UnlinkatFlags::NoRemoveDir);
        return Ok(());
    }
    back().map_err(|_| left(temp))?;
    Err(changed())
}

/// Deletes `name` in `folder`, unless it is not what was `seen`: it is moved to `temp` and looked
/// at there, so what was written since the last look goes back.
pub(super) fn take_out(folder: &OwnedFd, name: &str, temp: &str, seen: &Seen) -> io::Result<()> {
    renameat(folder, name, folder, temp).map_err(|err| match err {
        Errno::ENOENT => changed(),
        err => err.into(),
    })?;
    let deleted = if there(folder, temp, |out| out.moved(seen)) {
        unlinkat(folder, temp, UnlinkatFlags::NoRemoveDir).map_err(io::Error::from)
    } else {
        Err(changed())
    };
    if deleted.is_err() {
        put_new(folder, temp, name).map_err(|_| left(temp))?;
    }
    deleted
}

/// Whether what is named `name` in `folder` can be looked at and `is` so.
fn there(folder: &OwnedFd, name: &str, is: impl FnOnce(&Seen) -> bool) -> bool {
    stat(folder, name).is_ok_and(|seen| seen.is_some_and(|seen| is(&seen)))
}

/// Moves `temp` in `folder` to `name`, where nothing is: unlike a rename, it fails when there is
/// something.
pub(super) fn put_new(folder: &OwnedFd, temp: &str, name: &str) -> io::Result<()> {
    let linked = linkat(folder, temp, folder, name, AtFlags::empty()).inspect(|()| {
        // In place, whatever happens to its first name.
        let _ = unlinkat(folder, temp, UnlinkatFlags::NoRemoveDir);
    });
    let rename = || renamed(folder, temp, name, NEW);
    placed_new(linked, rename, || claim(folder, temp, name))
}

/// Whether `linked` put a new file in place; where the disk has no hard links (exFAT, some
/// network volumes), or it is a folder, `rename` does, or at last `claim`.
pub(super) fn placed_new(
    linked: nix::Result<()>,
    rename: impl FnOnce() -> nix::Result<()>,
    claim: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let taken = |err: &Errno| *err == Errno::EEXIST;
    let placed = linked.or_else(|err| if taken(&err) { Err(err) } else { rename() });
    match placed {
        Err(err) if !taken(&err) => claim(),
        placed => Ok(placed?),
    }
}

#[cfg(target_os = "macos")]
pub(super) const SWAP: u32 = nix::libc::RENAME_SWAP;
#[cfg(target_os = "macos")]
const NEW: u32 = nix::libc::RENAME_EXCL;
#[cfg(target_os = "linux")]
pub(super) const SWAP: u32 = nix::libc::RENAME_EXCHANGE;
#[cfg(target_os = "linux")]
const NEW: u32 = nix::libc::RENAME_NOREPLACE;

/// Renames `from` in `folder` to `to`: the two swapped ([`SWAP`]), or only where nothing is
/// ([`NEW`]). Some file systems have neither.
pub(super) fn renamed(folder: &OwnedFd, from: &str, to: &str, flags: u32) -> nix::Result<()> {
    let folder = folder.as_fd();
    let done = from.with_nix_path(|from| {
        // Two names: each may be refused.
        to.with_nix_path(|to| rename_in(folder, from, to, flags))
    })??;
    Errno::result(done).map(drop)
}

#[cfg(target_os = "macos")]
use crate::macos::rename_in;

/// The system call itself, as `file::rename_new`: musl has no function for it.
#[cfg(target_os = "linux")]
fn rename_in(
    folder: std::os::fd::BorrowedFd,
    from: &std::ffi::CStr,
    to: &std::ffi::CStr,
    flags: u32,
) -> std::ffi::c_long {
    use nix::libc;
    use std::os::fd::AsRawFd;
    let (folder, call) = (folder.as_raw_fd(), libc::SYS_renameat2);
    // SAFETY: the folder is open, and both names are NUL-terminated strings that live until the
    // call returns.
    unsafe { libc::syscall(call, folder, from.as_ptr(), folder, to.as_ptr(), flags) }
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

/// To read a file, never through a link; a FIFO put there meanwhile opens at once.
const READ: OFlag = OFlag::O_RDONLY
    .union(OFlag::O_CLOEXEC)
    .union(OFlag::O_NOFOLLOW)
    .union(OFlag::O_NONBLOCK);
/// A new file, never one that is there.
const CREATE: OFlag = OFlag::O_WRONLY
    .union(OFlag::O_CREAT)
    .union(OFlag::O_EXCL)
    .union(OFlag::O_CLOEXEC);
const OWNER_ONLY: Mode = Mode::S_IRUSR.union(Mode::S_IWUSR);

/// Makes `temp`, new in `folder`: what `kept` tells, whose bytes are in `saved`. Half made it is
/// removed.
fn made(folder: &OwnedFd, temp: &str, kept: &Kept, saved: &Path) -> io::Result<Seen> {
    if kept.link {
        let target = std::fs::read(saved)?;
        symlinkat(OsStr::from_bytes(&target), folder, temp)?;
    } else {
        let mut file = File::from(openat(folder, temp, CREATE, OWNER_ONLY)?);
        written(&mut file, kept, saved).inspect_err(|_| {
            let _ = unlinkat(folder, temp, UnlinkatFlags::NoRemoveDir);
        })?;
    }
    stat(folder, temp)?.ok_or_else(changed)
}

/// Writes `saved`'s bytes into the new file `file`, with its extended attributes, and `kept`'s
/// permissions once they are there.
fn written(file: &mut File, kept: &Kept, saved: &Path) -> io::Result<()> {
    let mut saved = File::open(saved)?;
    io::copy(&mut saved, file)?;
    crate::cow::copy_attributes(&saved, file);
    crate::mode::set(file, kept.perm)?;
    Ok(fsync(file)?)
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

//! Deletes a folder with all it holds, however deep it goes (38.21b2): what a language server put
//! in its cache is its own doing, and one that puts its folders under one another thousands of
//! times would end this process in a deletion that calls itself for each. Here every folder met is
//! moved up into one of our own first, and those are worked through one after the other: the stack,
//! the descriptors open and the length of a path stay as they are, whatever is deleted.

use std::io;
use std::path::Path;

/// Deletes the folder `path` for good, following no link; what keeps its user from deleting
/// something in it (its mode, macOS's flags and access lists) is taken off. The first thing that
/// could not go is the error: it stays, with the folders above it, and everything else goes.
#[cfg(unix)]
pub fn folder(path: &Path) -> io::Result<()> {
    unix::delete(path)
}

/// Windows's own deletion does not call itself for each folder.
#[cfg(not(unix))]
pub fn folder(path: &Path) -> io::Result<()> {
    std::fs::remove_dir_all(path)
}

/// Takes off what keeps the user from changing or deleting their own file or folder `path` (a
/// link itself); whether it helped, the next try says.
pub fn loosen(path: &Path) {
    #[cfg(target_os = "macos")]
    crate::macos::unlock(path);
    #[cfg(unix)]
    {
        use nix::sys::stat::{FchmodatFlags, Mode, fchmodat};
        let link = FchmodatFlags::NoFollowSymlink;
        let _ = fchmodat(nix::fcntl::AT_FDCWD, path, Mode::S_IRWXU, link);
    }
    #[cfg(not(unix))]
    let _ = path;
}

#[cfg(unix)]
mod unix {
    use std::ffi::{CStr, OsStr};
    use std::io;
    use std::os::fd::OwnedFd;
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    use nix::dir::Dir;
    use nix::fcntl::{AT_FDCWD, AtFlags, OFlag, openat, renameat};
    use nix::sys::stat::{Mode, SFlag, fstatat, mkdirat};
    use nix::unistd::{UnlinkatFlags, unlinkat};

    use super::loosen;

    /// The most times one folder is read: far more than one needs that nobody else writes to.
    const READS: usize = 100;

    /// Where the folders met go, each named by its number.
    struct Aside {
        path: PathBuf,
        dir: OwnedFd,
        moved: u64,
    }

    pub fn delete(path: &Path) -> io::Result<()> {
        // A link or a file is no folder to work in.
        open(path)?;
        // The files here first: on a full disk no folder can be made. What stays is met again.
        let _ = empty(path, None);
        // No name that is there already: it holds this moment and process.
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let nanos = now.unwrap_or_default().as_nanos();
        let own = path.join(format!(".hive-{}-{nanos}", std::process::id()));
        again(&[path], || mkdirat(AT_FDCWD, &own, Mode::S_IRWXU))?;
        let mut aside = Aside {
            dir: open(&own)?,
            path: own.clone(),
            moved: 0,
        };
        let mut done = empty(path, Some(&mut aside));
        let mut next = 0;
        while next < aside.moved {
            let folder = own.join(next.to_string());
            let emptied = empty(&folder, Some(&mut aside));
            done = done.and(emptied).and(remove(&folder, &own));
            next += 1;
        }
        done.and(remove(&own, path)).and(remove(path, path))
    }

    /// `act`, and once more with `paths` loosened when it is refused.
    fn again<T>(paths: &[&Path], act: impl Fn() -> nix::Result<T>) -> io::Result<T> {
        let done = act().or_else(|_| {
            paths.iter().for_each(|path| loosen(path));
            act()
        });
        Ok(done?)
    }

    /// The folder `path`; one a link names is refused.
    fn open(path: &Path) -> io::Result<OwnedFd> {
        let flags = [
            OFlag::O_RDONLY,
            OFlag::O_DIRECTORY,
            OFlag::O_NOFOLLOW,
            OFlag::O_CLOEXEC,
        ];
        let flags: OFlag = flags.into_iter().collect();
        again(&[path], || openat(AT_FDCWD, path, flags, Mode::empty()))
    }

    /// Deletes the empty folder `path` of the folder `above`.
    fn remove(path: &Path, above: &Path) -> io::Result<()> {
        let what = UnlinkatFlags::RemoveDir;
        again(&[above, path], || unlinkat(AT_FDCWD, path, what))
    }

    /// Deletes what the folder `path` holds, its folders moved to `aside`, or left when there is
    /// none.
    fn empty(path: &Path, mut aside: Option<&mut Aside>) -> io::Result<()> {
        // One that can be read may still not be entered, and then not every refusal says so.
        loosen(path);
        let own = aside.as_ref().map(|aside| aside.path.clone());
        let mut stuck = Ok(());
        // Read again while something goes: a folder read while it changes may leave some out.
        for _ in 0..READS {
            let dir = open(path)?;
            let mut gone = false;
            stuck = Ok(());
            for entry in Dir::from_fd(dir.try_clone()?)?.iter() {
                let entry = entry?;
                let name = entry.file_name();
                let at = path.join(OsStr::from_bytes(name.to_bytes()));
                if !matches!(name.to_bytes(), b"." | b"..") && Some(&at) != own.as_ref() {
                    let went = go((path, &dir), (&at, name), aside.as_deref_mut());
                    gone |= matches!(went, Ok(true));
                    stuck = stuck.and(went.map(drop));
                }
            }
            if !gone {
                break;
            }
        }
        stuck
    }

    /// Deletes the file or link `name`, at `at`, of the folder `dir`, at `path`, or moves it to
    /// `aside` when it is a folder; whether it went.
    fn go(
        (path, dir): (&Path, &OwnedFd),
        (at, name): (&Path, &CStr),
        aside: Option<&mut Aside>,
    ) -> io::Result<bool> {
        let link = AtFlags::AT_SYMLINK_NOFOLLOW;
        // An access list may refuse even this.
        let stat = again(&[path, at], || fstatat(dir, name, link))?;
        let kind = SFlag::from_bits_truncate(stat.st_mode) & SFlag::S_IFMT;
        if kind != SFlag::S_IFDIR {
            let what = UnlinkatFlags::NoRemoveDir;
            return again(&[path, at], || unlinkat(dir, name, what)).map(|()| true);
        }
        let Some(aside) = aside else {
            return Ok(false);
        };
        let number = aside.moved.to_string();
        again(&[path, at], || {
            renameat(dir, name, &aside.dir, number.as_str())
        })?;
        aside.moved += 1;
        Ok(true)
    }
}

#[cfg(test)]
#[cfg(unix)]
pub(crate) mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::PathBuf;

    /// Makes `levels` folders in one another in `top`, in chains short enough to name, each moved
    /// into the end of the next, as a server that may only write there can.
    pub(crate) fn deep(top: &Path, levels: usize) {
        const CHAIN: usize = 200;
        let end = |from: &Path| from.join(vec!["d"; CHAIN].join("/"));
        let mut last: Option<PathBuf> = None;
        for n in 0..levels.div_ceil(CHAIN) {
            let chain = top.join(n.to_string());
            fs::create_dir_all(end(&chain)).unwrap();
            if let Some(last) = last {
                fs::rename(last, end(&chain).join("in")).unwrap();
            }
            last = Some(chain);
        }
    }

    /// 20,000 levels, on a stack as small as a thread's may be: std's own deletion ends the process
    /// at some 10,000 on one of 2 MiB.
    #[test]
    fn a_folder_however_deep_is_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path().join("top");
        deep(&top, 20_000);
        fs::write(top.join("file"), "x").unwrap();
        let small = std::thread::Builder::new().stack_size(128 << 10);
        let at = top.clone();
        let deleted = small.spawn(move || folder(&at)).unwrap().join().unwrap();
        assert!(deleted.is_ok(), "{deleted:?}");
        assert!(!top.exists());
    }

    #[test]
    fn everything_in_a_folder_goes_and_nothing_a_link_names() {
        let dir = tempfile::tempdir().unwrap();
        let (top, other) = (dir.path().join("top"), dir.path().join("other"));
        fs::create_dir_all(top.join("a/b/c")).unwrap();
        fs::create_dir(&other).unwrap();
        fs::write(other.join("key"), "k").unwrap();
        symlink(&other, top.join("a/b/link")).unwrap();
        symlink(other.join("key"), top.join("key")).unwrap();
        // Names of our own do not get in the way.
        for name in ["0", "1", "a/0", "a/b/1"] {
            fs::create_dir(top.join(name)).unwrap();
        }
        for n in 0..1000 {
            fs::write(top.join(format!("a/b/c/{n}")), "x").unwrap();
        }
        folder(&top).unwrap();
        assert!(!top.exists());
        assert_eq!(fs::read(other.join("key")).unwrap(), b"k");
        // A link is no folder, nor is a file, nor nothing.
        symlink(&other, &top).unwrap();
        assert!(folder(&top).is_err());
        assert!(folder(&other.join("key")).is_err());
        let none = folder(&dir.path().join("none")).unwrap_err();
        assert_eq!(none.kind(), io::ErrorKind::NotFound);
        assert_eq!(fs::read(other.join("key")).unwrap(), b"k");
    }

    #[test]
    fn a_folder_nobody_may_read_or_write_goes_too() {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path().join("top");
        fs::create_dir_all(top.join("a/b")).unwrap();
        fs::write(top.join("a/b/c"), "x").unwrap();
        for (path, mode) in [("a/b/c", 0), ("a/b", 0), ("a", 0o500), ("", 0o500)] {
            let mode = fs::Permissions::from_mode(mode);
            fs::set_permissions(top.join(path), mode).unwrap();
        }
        folder(&top).unwrap();
        assert!(!top.exists());
    }

    /// A folder that may be listed and not entered (or not even that) tells nothing of what it
    /// holds until it is loosened, wherever it is.
    #[test]
    fn a_folder_that_may_be_listed_and_not_entered_goes_too() {
        for mode in [0o600, 0o400, 0o200] {
            let dir = tempfile::tempdir().unwrap();
            let top = dir.path().join("top");
            fs::create_dir_all(top.join("a/b/c")).unwrap();
            for path in ["f", "a/f", "a/b/f", "a/b/c/f"] {
                fs::write(top.join(path), "x").unwrap();
            }
            for path in ["a/b/c", "a/b", "a", ""] {
                let mode = fs::Permissions::from_mode(mode);
                fs::set_permissions(top.join(path), mode).unwrap();
            }
            folder(&top).unwrap();
            assert!(!top.exists(), "{mode:o}");
        }
    }

    /// Where no folder can be made (a full disk; here a name too long) the files here still go, so
    /// the next try has room.
    #[test]
    fn the_files_go_even_where_no_folder_can_be_made() {
        let dir = tempfile::tempdir().unwrap();
        let longest = usize::try_from(nix::libc::PATH_MAX).unwrap() - 10;
        let mut top = dir.path().to_owned();
        while top.as_os_str().len() + 1 < longest {
            let left = longest - top.as_os_str().len() - 1;
            top.push("d".repeat(left.min(100)));
        }
        fs::create_dir_all(top.join("a")).unwrap();
        fs::write(top.join("f"), "x").unwrap();
        assert!(folder(&top).is_err());
        assert!(!top.join("f").exists() && top.join("a").exists());
    }

    /// What macOS lets a server put on its own files: a flag that keeps them as they are, and an
    /// access list that refuses their deletion, or even a look at them.
    #[cfg(target_os = "macos")]
    #[test]
    fn flags_and_access_lists_are_taken_off() {
        let dir = tempfile::tempdir().unwrap();
        let (top, other) = (dir.path().join("top"), dir.path().join("other"));
        let run = |program: &str, args: &[&str], path: &Path| {
            let mut command = std::process::Command::new(program);
            let ran = command.args(args).arg(path).status();
            assert!(ran.unwrap().success(), "{program} {args:?}");
        };
        let deny = ["+a", "everyone deny delete,delete_child,writesecurity"];
        for path in ["a/b", "c", "d/e", "g"] {
            fs::create_dir_all(top.join(path)).unwrap();
        }
        for path in ["a/b/f", "c/f", "d/e/f", "g/f"] {
            fs::write(top.join(path), "x").unwrap();
        }
        fs::write(&other, "x").unwrap();
        symlink(&other, top.join("link")).unwrap();
        run("/usr/bin/chflags", &["uchg"], &other);
        run("/usr/bin/chflags", &["-h", "uchg"], &top.join("link"));
        // Of a link itself, too.
        symlink(&other, top.join("g/link")).unwrap();
        let look = ["-h", "+a", "everyone deny readattr"];
        run("/bin/chmod", &look, &top.join("g/link"));
        for path in ["a/b/f", "a/b", "a", ""] {
            run("/usr/bin/chflags", &["uchg"], &top.join(path));
        }
        for path in ["c/f", "c"] {
            run("/bin/chmod", &deny, &top.join(path));
        }
        let looks = "readattr,readextattr,readsecurity";
        for (path, rights) in [
            ("d/e/f", "read"),
            ("d/e", "list,search"),
            ("d", "list,search"),
        ] {
            let deny = format!("everyone deny {rights},{looks}");
            run("/bin/chmod", &["+a", &deny], &top.join(path));
        }
        // Alone, in a folder that is as it should be.
        run(
            "/bin/chmod",
            &["+a", "everyone deny readattr"],
            &top.join("g/f"),
        );
        assert!(fs::symlink_metadata(top.join("g/f")).is_err());
        assert!(fs::remove_dir_all(&top).is_err());
        folder(&top).unwrap();
        assert!(!top.exists());
        // No name a file may have: nothing to take off.
        loosen(Path::new("a\0b"));
        // What the link named keeps its own.
        assert!(fs::remove_file(&other).is_err());
        run("/usr/bin/chflags", &["nouchg"], &other);
    }
}

//! What a worktree takes on disk, and when something in it last changed (38.13), read only when
//! the user asks which worktrees to remove. Only the names, sizes and dates of its files are
//! read, never through a link, and never past [`Bounds`].

use std::collections::HashSet;
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

/// How long nothing touches a worktree before it is said to be idle: 7 days.
pub const IDLE_MS: u64 = 7 * 24 * 60 * 60 * 1000;

/// How much of a worktree is read at most.
#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    pub entries: u64,
    pub time: Duration,
}

impl Default for Bounds {
    /// 2 million files, one minute.
    fn default() -> Self {
        Self {
            entries: 2_000_000,
            time: Duration::from_secs(60),
        }
    }
}

/// What was read of a worktree.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Used {
    pub bytes: u64,
    /// There is more than was read: past the bounds, or in a folder that cannot be read.
    pub partial: bool,
    /// When the newest file or folder last changed.
    pub changed_ms: u64,
}

/// The bytes `meta`'s file takes on disk (a sparse or compressed one takes fewer than its length).
#[cfg(unix)]
fn on_disk(meta: &Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.blocks() * 512
}

#[cfg(windows)]
fn on_disk(meta: &Metadata) -> u64 {
    meta.len()
}

/// Which file `meta` is of, when it has other names, on this disk.
#[cfg(unix)]
fn named_again(meta: &Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    (meta.is_file() && meta.nlink() > 1).then(|| (meta.dev(), meta.ino()))
}

#[cfg(windows)]
fn named_again(_: &Metadata) -> Option<(u64, u64)> {
    None
}

/// When `meta`'s file last changed, in milliseconds since the Unix epoch.
pub fn changed_ms(meta: &Metadata) -> u64 {
    let since = meta.modified().ok();
    let since = since.and_then(|at| at.duration_since(UNIX_EPOCH).ok());
    since.map_or(0, |since| since.as_millis() as u64)
}

/// Measures the folder `dir` within `bounds`; `None` once `stop` says nobody waits for it.
pub fn measure(dir: &Path, bounds: Bounds, stop: &dyn Fn() -> bool) -> Option<Used> {
    let started = Instant::now();
    let mut used = Used::default();
    let mut linked = HashSet::new();
    let mut folders: Vec<PathBuf> = vec![dir.to_owned()];
    let mut read = 0;
    while let Some(folder) = folders.pop() {
        if stop() {
            return None;
        }
        let Ok(entries) = std::fs::read_dir(&folder) else {
            used.partial = true;
            continue;
        };
        for entry in entries {
            read += 1;
            if read > bounds.entries || started.elapsed() >= bounds.time {
                used.partial = true;
                return Some(used);
            }
            // Of the link itself, for a link; one gone meanwhile takes nothing.
            let Some((entry, meta)) = entry.ok().and_then(|e| e.metadata().ok().map(|m| (e, m)))
            else {
                continue;
            };
            used.changed_ms = used.changed_ms.max(changed_ms(&meta));
            if named_again(&meta).is_none_or(|file| linked.insert(file)) {
                used.bytes += on_disk(&meta);
            }
            if meta.is_dir() {
                folders.push(entry.path());
            }
        }
    }
    Some(used)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(entries: u64, time: Duration) -> Bounds {
        Bounds { entries, time }
    }

    #[test]
    fn it_adds_up_every_file_once_and_tells_the_newest() {
        let tmp = tempfile::tempdir().unwrap();
        let at = tmp.path();
        std::fs::create_dir_all(at.join("a/b")).unwrap();
        std::fs::write(at.join("a/b/big"), vec![1; 100_000]).unwrap();
        std::fs::write(at.join("small"), "x").unwrap();
        let used = measure(at, Bounds::default(), &|| false).unwrap();
        assert!((100_000..400_000).contains(&used.bytes), "{used:?}");
        assert!(!used.partial);
        let newest = changed_ms(&at.join("small").metadata().unwrap());
        let big = changed_ms(&at.join("a/b/big").metadata().unwrap());
        assert_eq!(used.changed_ms, newest.max(big));

        // Another name of the same file takes nothing more.
        #[cfg(unix)]
        {
            std::fs::hard_link(at.join("a/b/big"), at.join("again")).unwrap();
            let again = measure(at, Bounds::default(), &|| false).unwrap();
            assert_eq!(again.bytes, used.bytes);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_not_followed_and_a_closed_folder_is_said() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let (at, other) = (tmp.path().join("w"), tmp.path().join("other"));
        std::fs::create_dir_all(at.join("shut")).unwrap();
        std::fs::create_dir(&other).unwrap();
        std::fs::write(other.join("big"), vec![1; 1 << 20]).unwrap();
        std::os::unix::fs::symlink(&other, at.join("link")).unwrap();
        let used = measure(&at, Bounds::default(), &|| false).unwrap();
        assert!(used.bytes < 1 << 20, "{used:?}");
        assert!(!used.partial);
        let mode = |mode| std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(at.join("shut"), mode(0o000)).unwrap();
        let used = measure(&at, Bounds::default(), &|| false).unwrap();
        std::fs::set_permissions(at.join("shut"), mode(0o755)).unwrap();
        assert!(used.partial);
    }

    #[test]
    fn it_stops_at_its_bounds_and_when_nobody_waits() {
        let tmp = tempfile::tempdir().unwrap();
        for name in ["a", "b", "c"] {
            std::fs::write(tmp.path().join(name), "x").unwrap();
        }
        let minute = Duration::from_secs(60);
        let partial = |entries, time| {
            let used = measure(tmp.path(), bounds(entries, time), &|| false);
            used.unwrap().partial
        };
        assert!(partial(2, minute));
        assert!(!partial(3, minute));
        assert!(partial(3, Duration::ZERO));
        assert_eq!(measure(tmp.path(), Bounds::default(), &|| true), None);
    }
}

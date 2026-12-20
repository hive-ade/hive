//! A downloaded update's installer, kept in the app's cache folder until it is installed
//! instead of in memory for the rest of the run (19.11).

use std::io::Write as _;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// The installer's file name in the cache folder.
pub const FILE: &str = "update";

/// The installer saved by [`save`]; dropping it removes the file.
#[derive(Debug)]
pub struct Saved {
    path: PathBuf,
    /// The length and SHA-256 of the bytes whose signature the download checked. The installer
    /// does not check it again, so the file must still match them when read back: another
    /// process of the user swapping it before the install is refused.
    len: usize,
    hash: [u8; 32],
}

fn hash(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// Removes an installer left by an earlier run (ended before installing it): never installed,
/// as nothing of this run vouches for it.
pub fn clear(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(FILE));
}

/// The file an install leaves for the next start (33.17): the version installed.
pub const INSTALLED: &str = "installed";

/// Notes in `dir` that `version` is being installed; the next start reads it ([`installed`]).
/// A note that cannot be written only loses the "updated" notice. Whatever was there goes
/// first, and the note is created anew, readable by the user only: a link put there is removed,
/// never written through.
pub fn mark(dir: &Path, version: &str) {
    let path = dir.join(INSTALLED);
    let _ = std::fs::remove_file(&path);
    let mut options = std::fs::File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let _ = options
        .open(&path)
        .and_then(|mut file| file.write_all(version.as_bytes()));
}

/// Whether an install noted in `dir` ([`mark`]) put `version` (the running app's) in place. The
/// note is removed either way: it is told once, and an install that failed, or a later
/// install by hand, does not say "updated". Only a regular file is read: this runs as the app
/// starts, on its main thread, so a link or a FIFO put there must not be opened (a FIFO would
/// block every launch).
pub fn installed(dir: &Path, version: &str) -> bool {
    use std::io::Read as _;
    let path = dir.join(INSTALLED);
    let regular = std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.file_type().is_file());
    let mut noted = String::new();
    // At most a version's length is read: the file is ours, but the folder is the user's.
    let read = regular.then(|| {
        std::fs::File::open(&path).and_then(|file| file.take(64).read_to_string(&mut noted))
    });
    let _ = std::fs::remove_file(&path);
    read.is_some_and(|read| read.is_ok_and(|_| noted == version))
}

/// Writes `bytes` to [`FILE`] in `dir` (created if missing), readable by the user only.
pub fn save(dir: &Path, bytes: &[u8]) -> Result<Saved, String> {
    let path = dir.join(FILE);
    let mut options = std::fs::File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    // A file already there (mode unknown) goes first: `create_new` then sets ours.
    clear(dir);
    let saved = Saved {
        path,
        len: bytes.len(),
        hash: hash(bytes),
    };
    std::fs::create_dir_all(dir)
        .and_then(|()| options.open(&saved.path))
        .and_then(|mut file| file.write_all(bytes))
        .map_err(|error| format!("cannot save the update: {error}"))?;
    Ok(saved)
}

impl Saved {
    /// The installer as it was saved, read once: these very bytes are the ones checked and
    /// installed. A missing or changed file is an error.
    pub fn read(&self) -> Result<Vec<u8>, String> {
        let bytes = std::fs::read(&self.path)
            .map_err(|error| format!("cannot read the update: {error}"))?;
        if bytes.len() != self.len || hash(&bytes) != self.hash {
            return Err("the downloaded update changed; it is downloaded again next start".into());
        }
        Ok(bytes)
    }
}

impl Drop for Saved {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_installer_is_saved_privately_read_back_and_removed() {
        let tmp = crate::tests::scratch("update-saved");
        let dir = tmp.join("cache");
        let path = dir.join(FILE);
        let saved = save(&dir, b"setup").unwrap();
        assert_eq!(saved.read(), Ok(b"setup".to_vec()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        drop(saved);
        assert!(!path.exists());
    }

    #[test]
    fn a_file_already_there_is_replaced_with_a_private_one() {
        let tmp = crate::tests::scratch("update-replaced");
        let path = tmp.join(FILE);
        std::fs::write(&path, "older").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let open = std::fs::Permissions::from_mode(0o644);
            std::fs::set_permissions(&path, open).unwrap();
        }
        let saved = save(&tmp, b"setup").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"setup");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        drop(saved);
    }

    #[test]
    fn a_missing_or_changed_installer_is_refused() {
        let tmp = crate::tests::scratch("update-changed");
        let path = tmp.join(FILE);
        let saved = save(&tmp, b"setup").unwrap();
        let changed =
            Err("the downloaded update changed; it is downloaded again next start".into());
        // Cut short, the same length changed, or longer.
        for other in [&b"set"[..], b"setUP", b"setup!"] {
            std::fs::write(&path, other).unwrap();
            assert_eq!(saved.read(), changed, "{other:?}");
        }
        std::fs::remove_file(&path).unwrap();
        let missing = saved.read().unwrap_err();
        assert!(missing.starts_with("cannot read the update: "), "{missing}");
    }

    #[test]
    fn an_earlier_runs_installer_is_cleared_and_a_folder_that_cannot_hold_it_fails() {
        let tmp = crate::tests::scratch("update-cleared");
        let path = tmp.join(FILE);
        std::fs::write(&path, "stale").unwrap();
        clear(&tmp);
        assert!(!path.exists());
        // The cache folder is a file.
        let blocked = tmp.join("file");
        std::fs::write(&blocked, "").unwrap();
        let failed = save(&blocked, b"setup").unwrap_err();
        assert!(failed.starts_with("cannot save the update: "), "{failed}");
    }

    #[test]
    fn an_install_is_told_once_to_the_version_it_installed() {
        let tmp = crate::tests::scratch("update-installed");
        let path = tmp.join(INSTALLED);
        assert!(!installed(&tmp, "0.2.0"));
        mark(&tmp, "0.2.0");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "0.2.0");
        assert!(installed(&tmp, "0.2.0"));
        assert!(!path.exists());
        assert!(!installed(&tmp, "0.2.0"));
        // An install that failed, or one by hand since: another version runs.
        mark(&tmp, "0.3.0");
        assert!(!installed(&tmp, "0.2.0"));
        assert!(!path.exists());
        // Only a version's length is read.
        std::fs::write(&path, format!("0.2.0{}", " ".repeat(100))).unwrap();
        assert!(!installed(&tmp, "0.2.0"));
        let long = "1".repeat(64);
        std::fs::write(&path, format!("{long}2")).unwrap();
        assert!(installed(&tmp, &long));
        // A folder that cannot hold the note: no note, no error.
        mark(&tmp.join("missing"), "0.2.0");
        assert!(!tmp.join("missing").exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_note_is_written_privately_and_never_through_a_link() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = crate::tests::scratch("update-mark-link");
        let path = tmp.join(INSTALLED);
        let target = tmp.join("target");
        std::fs::write(&target, "kept").unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
        mark(&tmp, "0.2.0");
        // The link is replaced by the note; what it pointed at is untouched.
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "kept");
        let meta = std::fs::symlink_metadata(&path).unwrap();
        assert!(meta.file_type().is_file());
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "0.2.0");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_or_a_fifo_in_the_notes_place_is_not_read_and_is_removed() {
        let tmp = crate::tests::scratch("update-installed-odd");
        let path = tmp.join(INSTALLED);
        // A link to a note that names the running version: not followed.
        let target = tmp.join("target");
        std::fs::write(&target, "0.2.0").unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
        assert!(!installed(&tmp, "0.2.0"));
        assert!(std::fs::symlink_metadata(&path).is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "0.2.0");
        // A FIFO with no writer, which an open would wait on forever: on a thread of its own,
        // so a regression fails the test instead of hanging it.
        let made = std::process::Command::new("mkfifo").arg(&path).status();
        assert!(made.unwrap().success());
        let (tx, rx) = std::sync::mpsc::channel();
        let dir = tmp.clone();
        std::thread::spawn(move || tx.send(installed(&dir, "0.2.0")).unwrap());
        let seen = rx.recv_timeout(std::time::Duration::from_secs(10));
        assert_eq!(seen, Ok(false));
        assert!(std::fs::symlink_metadata(&path).is_err());
        // A folder in its place: not read, and left there.
        std::fs::create_dir(&path).unwrap();
        assert!(!installed(&tmp, "0.2.0"));
    }
}

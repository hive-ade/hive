//! What the service keeps per worktree in Hive's folder (22.1), never inside `.git` (#56): one
//! JSON file `{<worktree path>: <its data>}` ([`JsonStore`]: written atomically with mode
//! `0600`, refused past its size cap, so it never grows without bound, and never written over
//! when it cannot be used). A worktree's data goes when it is removed
//! ([`WorktreeStore::forget`]), and, at the next change, once its folder is gone (removed
//! outside Hive). The seen marks of the diff (27.1, [`crate::seen`]) keep theirs here.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::json_store::JsonStore;

/// Each worktree's `T` in one file of at most `limit` bytes.
pub struct WorktreeStore<T> {
    file: JsonStore<BTreeMap<String, T>>,
    lock: Mutex<()>,
}

impl<T: Serialize + DeserializeOwned + Default + PartialEq> WorktreeStore<T> {
    pub fn new(file: PathBuf, limit: u64) -> Self {
        Self {
            file: JsonStore::new(file, limit),
            lock: Mutex::new(()),
        }
    }

    /// `worktree`'s data; the default when it has none.
    pub fn get(&self, worktree: &str) -> T {
        let _lock = self.lock();
        self.read().remove(worktree).unwrap_or_default()
    }

    /// Changes `worktree`'s data with `change` and saves it, with the worktrees whose folder is
    /// gone left out, and `worktree` too when it is left with the default. Nothing is saved, and
    /// the error says why, when the file would be over its cap or the one there cannot be read.
    pub fn update(&self, worktree: &str, change: impl FnOnce(&mut T)) -> io::Result<()> {
        let _lock = self.lock();
        let mut all = self.read();
        all.retain(|path, _| Path::new(path).is_dir());
        let mut data = all.remove(worktree).unwrap_or_default();
        change(&mut data);
        if data != T::default() {
            all.insert(worktree.to_owned(), data);
        }
        self.file.write(&all)
    }

    /// Every worktree's data; `None` when the file is there but cannot be used, so what its
    /// data names is never taken for unnamed. A missing file has none.
    pub fn told(&self) -> Option<BTreeMap<String, T>> {
        let _lock = self.lock();
        self.file.told()
    }

    /// Every worktree's data.
    pub fn all(&self) -> BTreeMap<String, T> {
        let _lock = self.lock();
        self.read()
    }

    /// Changes every worktree's data with `change` and saves it, as [`WorktreeStore::update`]
    /// does: the worktrees whose folder is gone and those left with the default are left out.
    /// Nothing is saved when `change` fails, the file would be over its cap or the one there
    /// cannot be read.
    pub fn update_all(
        &self,
        // Not generic over the change: one copy per `T` (and so one coverage record).
        change: &mut dyn FnMut(&mut BTreeMap<String, T>) -> io::Result<()>,
    ) -> io::Result<()> {
        let _lock = self.lock();
        let mut all = self.read();
        all.retain(|path, _| Path::new(path).is_dir());
        change(&mut all)?;
        all.retain(|_, data| *data != T::default());
        self.file.write(&all)
    }

    /// Drops the data of `worktrees` (removed ones); nothing is written when none has any, or
    /// the file cannot be used (it is left as it is, for the next change to deal with).
    pub fn forget(&self, worktrees: &[String]) -> io::Result<()> {
        let _lock = self.lock();
        let mut all = self.file.peek().unwrap_or_default();
        let before = all.len();
        all.retain(|path, _| !worktrees.contains(path));
        if all.len() == before {
            return Ok(());
        }
        self.file.write(&all)
    }

    /// Moves the data of the worktree `from`, just renamed, to `to`; nothing is written when it
    /// has none.
    pub fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        let _lock = self.lock();
        let mut all = self.file.peek().unwrap_or_default();
        let Some(data) = all.remove(from) else {
            return Ok(());
        };
        all.insert(to.to_owned(), data);
        self.file.write(&all)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The file's data; a missing file, or one that cannot be used, counts as none.
    fn read(&self) -> BTreeMap<String, T> {
        self.file.read().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Store = WorktreeStore<BTreeMap<String, String>>;

    fn folder(tmp: &tempfile::TempDir, name: &str) -> String {
        let dir = tmp.path().join(name);
        std::fs::create_dir(&dir).unwrap();
        dir.display().to_string()
    }

    fn data(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn each_worktree_keeps_its_data_across_restarts() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (folder(&tmp, "a"), folder(&tmp, "b"));
        let file = tmp.path().join("hive/store.json");
        let store = Store::new(file.clone(), 4096);
        assert_eq!(store.get(&a), data(&[]));
        store.update(&a, |d| d.extend(data(&[("x", "1")]))).unwrap();
        store.update(&b, |d| d.extend(data(&[("y", "2")]))).unwrap();
        store.update(&a, |d| d.extend(data(&[("z", "3")]))).unwrap();
        let again = Store::new(file.clone(), 4096);
        assert_eq!(again.get(&a), data(&[("x", "1"), ("z", "3")]));
        assert_eq!(again.get(&b), data(&[("y", "2")]));
        // Private, and out of `.git`: Hive's own folder.
        #[cfg(unix)]
        assert_eq!(
            crate::mode::of(&std::fs::metadata(&file).unwrap()) & 0o777,
            0o600
        );
    }

    #[test]
    fn a_worktree_left_with_nothing_or_gone_leaves_the_file() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (folder(&tmp, "a"), folder(&tmp, "b"));
        let file = tmp.path().join("store.json");
        let store = Store::new(file.clone(), 4096);
        store.update(&a, |d| d.extend(data(&[("x", "1")]))).unwrap();
        store.update(&b, |d| d.extend(data(&[("y", "2")]))).unwrap();
        store.update(&a, BTreeMap::clear).unwrap();
        let only = |path: &str, pair| {
            serde_json::to_string(
                &[(path, data(&[pair]))]
                    .into_iter()
                    .collect::<BTreeMap<_, _>>(),
            )
            .unwrap()
        };
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            only(&b, ("y", "2"))
        );
        // Removed outside Hive: gone at the next change.
        std::fs::remove_dir(&b).unwrap();
        store.update(&a, |d| d.extend(data(&[("x", "1")]))).unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            only(&a, ("x", "1"))
        );
    }

    #[test]
    fn a_removed_worktree_forgets_its_data() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("hive/store.json");
        let store = Store::new(file.clone(), 4096);
        store.forget(&["/x".into()]).unwrap();
        assert!(!file.exists());
        let [a, b] = ["a", "b"].map(|w| {
            let dir = folder(&tmp, w);
            store
                .update(&dir, |d| d.extend(data(&[("k", "v")])))
                .unwrap();
            dir
        });
        let saved = std::fs::read(&file).unwrap();
        // Nothing of its own: not written again.
        std::fs::write(&file, &saved[..saved.len() - 1]).unwrap();
        store.forget(&["/x".into()]).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), &saved[..saved.len() - 1]);
        std::fs::write(&file, &saved).unwrap();
        store.forget(&[a.clone(), "/x".into()]).unwrap();
        assert_eq!(store.get(&a), data(&[]));
        assert_eq!(store.get(&b), data(&[("k", "v")]));
    }

    #[test]
    fn a_renamed_worktree_keeps_its_data() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("hive/store.json");
        let store = Store::new(file.clone(), 4096);
        store.rename("/x", "/y").unwrap();
        assert!(!file.exists());
        let (a, b) = (folder(&tmp, "a"), folder(&tmp, "b"));
        store.update(&a, |d| d.extend(data(&[("x", "1")]))).unwrap();
        store.update(&b, |d| d.extend(data(&[("y", "2")]))).unwrap();
        store.rename(&a, "/new").unwrap();
        assert_eq!(store.get(&a), data(&[]));
        assert_eq!(store.get("/new"), data(&[("x", "1")]));
        assert_eq!(store.get(&b), data(&[("y", "2")]));
    }

    #[test]
    fn one_change_can_keep_or_leave_a_worktree() {
        let tmp = tempfile::tempdir().unwrap();
        let a = folder(&tmp, "a");
        let store = Store::new(tmp.path().join("store.json"), 4096);
        // The same change, once with data and once without (as a caller setting a value does).
        let set = |pairs: &[(&str, &str)]| store.update(&a, |d| *d = data(pairs)).unwrap();
        set(&[("x", "1")]);
        assert_eq!(store.get(&a), data(&[("x", "1")]));
        set(&[]);
        assert!(store.all().is_empty());
    }

    #[test]
    fn every_worktree_changes_at_once() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (folder(&tmp, "a"), folder(&tmp, "b"));
        let file = tmp.path().join("store.json");
        let store = Store::new(file.clone(), 4096);
        store.update(&a, |d| d.extend(data(&[("x", "1")]))).unwrap();
        store.update(&b, |d| d.extend(data(&[("y", "2")]))).unwrap();
        // A failing change saves nothing.
        let failed = store.update_all(&mut |all| {
            all.clear();
            Err(io::Error::other("no"))
        });
        assert_eq!(failed.unwrap_err().to_string(), "no");
        assert_eq!(store.get(&a), data(&[("x", "1")]));
        assert_eq!(store.all().len(), 2);
        // Emptied and gone worktrees are left out; the others are saved.
        std::fs::remove_dir(&b).unwrap();
        let c = folder(&tmp, "c");
        store
            .update_all(&mut |all| {
                assert!(!all.contains_key(&b));
                all.insert(a.clone(), data(&[]));
                all.insert(c.clone(), data(&[("z", "3")]));
                Ok(())
            })
            .unwrap();
        let saved: BTreeMap<String, BTreeMap<String, String>> =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(saved.into_keys().collect::<Vec<_>>(), [c]);
    }

    #[test]
    fn the_file_is_capped() {
        let tmp = tempfile::tempdir().unwrap();
        let a = folder(&tmp, "a");
        let file = tmp.path().join("store.json");
        Store::new(file.clone(), 4096)
            .update(&a, |d| d.extend(data(&[("x", "1")])))
            .unwrap();
        let saved = std::fs::read_to_string(&file).unwrap();
        // Room for `,"y":"vvvv"` exactly.
        let limit = saved.len() + 11;
        let store = Store::new(file.clone(), limit as u64);
        let err = store
            .update(&a, |d| d.extend(data(&[("y", "vvvvv")])))
            .unwrap_err();
        let message = format!("store.json would be over {limit} bytes");
        assert_eq!(err.to_string(), message);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), saved);
        // Exactly at the cap is kept; a file over the cap read back counts as none.
        store
            .update(&a, |d| d.extend(data(&[("y", "vvvv")])))
            .unwrap();
        assert_eq!(std::fs::read(&file).unwrap().len(), limit);
        assert_eq!(store.get(&a).len(), 2);
        let over = Store::new(file, limit as u64 - 1);
        assert_eq!(over.get(&a), data(&[]));
    }

    #[test]
    fn a_bad_file_counts_as_empty() {
        let tmp = tempfile::tempdir().unwrap();
        let a = folder(&tmp, "a");
        let file = tmp.path().join("store.json");
        for bad in ["{", "[]", r#"{"/x":1}"#] {
            std::fs::write(&file, bad).unwrap();
            let store = Store::new(file.clone(), 4096);
            assert_eq!(store.get(&a), data(&[]));
            store.update(&a, |d| d.extend(data(&[("x", "1")]))).unwrap();
            assert_eq!(store.get(&a), data(&[("x", "1")]));
        }
    }

    /// The bad, oversized and newer (another shape) forms of a file `saved` with `"x":"1"` in it.
    fn bad_files(saved: &str) -> [String; 3] {
        let cut = saved[..saved.len() - 1].to_owned();
        let over = format!("{saved}{}", " ".repeat(4096 - saved.len() + 1));
        let newer = saved.replace(r#""x":"1""#, r#""x":{"v":2}"#);
        [cut, over, newer]
    }

    #[test]
    fn a_file_that_cannot_be_used_is_told_apart_from_none() {
        let tmp = tempfile::tempdir().unwrap();
        let a = folder(&tmp, "a");
        let file = tmp.path().join("store.json");
        let store = Store::new(file.clone(), 4096);
        assert_eq!(store.told(), Some(BTreeMap::new()));
        store.update(&a, |d| d.extend(data(&[("x", "1")]))).unwrap();
        let all = BTreeMap::from([(a, data(&[("x", "1")]))]);
        assert_eq!(store.told(), Some(all));
        let saved = std::fs::read_to_string(&file).unwrap();
        for bad in bad_files(&saved) {
            std::fs::write(&file, &bad).unwrap();
            assert_eq!(store.told(), None, "{bad}");
            // Only asked: neither moved aside nor said.
            assert_eq!(std::fs::read_to_string(&file).unwrap(), bad);
            assert!(crate::json_store::warnings().is_empty(), "{bad}");
        }
    }

    #[test]
    fn a_bad_file_is_kept_aside_and_the_next_save_wipes_nothing_else() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (folder(&tmp, "a"), folder(&tmp, "b"));
        let file = tmp.path().join("store.json");
        let aside = tmp.path().join("store.json.corrupt");
        let store = Store::new(file.clone(), 4096);
        store.update(&a, |d| d.extend(data(&[("x", "1")]))).unwrap();
        store.update(&b, |d| d.extend(data(&[("y", "2")]))).unwrap();
        let saved = std::fs::read_to_string(&file).unwrap();
        for bad in bad_files(&saved) {
            std::fs::write(&file, &bad).unwrap();
            // The service keeps working: the next change saves its own worktree…
            store.update(&a, |d| d.extend(data(&[("z", "3")]))).unwrap();
            assert_eq!(store.get(&a), data(&[("z", "3")]));
            // …and every other worktree's data is still on disk, as it was.
            assert_eq!(std::fs::read_to_string(&aside).unwrap(), bad);
            assert_eq!(crate::json_store::warnings().len(), 1, "{bad}");
            std::fs::write(&file, &saved).unwrap();
            assert_eq!(store.get(&b), data(&[("y", "2")]));
        }
        // Only read: moved aside all the same.
        std::fs::write(&file, "{").unwrap();
        assert_eq!(store.all(), BTreeMap::new());
        assert_eq!(std::fs::read_to_string(&aside).unwrap(), "{");
        assert_eq!(crate::json_store::warnings().len(), 1);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_never_saved_over() {
        // A folder in its place: unreadable as root too (the permissions case is
        // `json_store`'s).
        let tmp = tempfile::tempdir().unwrap();
        let a = folder(&tmp, "a");
        let file = tmp.path().join("store.json");
        std::fs::create_dir(&file).unwrap();
        std::fs::write(file.join("kept"), "x").unwrap();
        let store = Store::new(file.clone(), 4096);
        assert_eq!(store.get(&a), data(&[]));
        let err = store
            .update(&a, |d| d.extend(data(&[("z", "3")])))
            .unwrap_err();
        assert!(
            err.to_string().ends_with(", so it is not written over"),
            "{err}"
        );
        assert!(store.update_all(&mut |_| Ok(())).is_err());
        // Nothing it can see to drop: left alone.
        store.forget(std::slice::from_ref(&a)).unwrap();
        assert_eq!(crate::json_store::warnings().len(), 1);
        assert_eq!(std::fs::read_to_string(file.join("kept")).unwrap(), "x");
        assert!(!tmp.path().join("store.json.corrupt").exists());
    }
}

//! The texts of the files the owner marked seen (37.12): what "Since I saw it" compares a file
//! with. Each is a file of `<data>/seen/` named by the git blob id its mark names
//! ([`crate::seen`]), so a mark needs nothing more to find it, and equal texts are kept once.
//!
//! A text is read once: it is copied here, and git hashes the copy, so what is kept is exactly
//! what the mark names, though the file changes meanwhile. A file is copied through no link
//! (`file::PlainFiles`), and only when the viewer could show it: text of at most
//! [`file::TEXT_LIMIT`].
//!
//! Apart from the turns' snapshots ([`crate::snapshot`]), whose store drops what no turn names.
//! It is bounded: at most [`BATCH_LIMIT`] kept by one marking and [`SIZE_CAP`] in all, the least
//! recently marked out first; none for longer than [`AGE`], as it may hold a secret; and what no
//! mark names goes ([`Held::clean`]). Whoever adds or
//! cleans holds it ([`SeenTexts::hold`]), so a clean-up never drops a text whose mark is about
//! to be saved. Nothing of a text is ever logged.

use std::collections::HashSet;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::file::{self, PlainFiles, Side};
use crate::{git, mode};

/// The most bytes one marking keeps: past it the files left are marked with no text kept, so
/// "Mark all as seen" on a huge change copies little.
pub const BATCH_LIMIT: u64 = 67_108_864; // 64 MiB
/// The most bytes kept in all.
pub const SIZE_CAP: u64 = 268_435_456; // 256 MiB
/// The longest a text is kept after it was last marked: as an agent's turn is.
pub const AGE: Duration = Duration::from_millis(crate::snapshot::AGE_MS);
/// The threads one marking copies its files on, and the fewest files worth another one: making
/// thousands of files one by one would take seconds.
const THREADS: usize = 8;
const SHARE: usize = 64;

/// The folder of the texts.
pub struct SeenTexts {
    dir: PathBuf,
    batch: u64,
    cap: u64,
    lock: Mutex<()>,
}

/// The texts, held by the one marking or cleaning them.
pub struct Held<'a> {
    texts: &'a SeenTexts,
    _lock: MutexGuard<'a, ()>,
}

impl SeenTexts {
    /// The texts in `dir`, at most `batch` bytes kept by one marking and `cap` in all.
    pub fn new(dir: PathBuf, batch: u64, cap: u64) -> Self {
        Self {
            dir,
            batch,
            cap,
            lock: Mutex::new(()),
        }
    }

    pub fn hold(&self) -> Held<'_> {
        Held {
            texts: self,
            _lock: self.lock.lock().unwrap_or_else(PoisonError::into_inner),
        }
    }

    /// Whether the text of the blob `id` is kept.
    pub fn has(&self, id: &str) -> bool {
        self.at(id).is_some_and(|at| at.is_file())
    }

    /// The text of the blob `id`, checked to be that blob by the git of the worktree at `dir`:
    /// one that is gone or damaged (a crash as it was written) is none.
    pub fn read(&self, dir: &Path, id: &str) -> Option<Vec<u8>> {
        let mut kept = std::fs::File::open(self.at(id)?).ok()?;
        let Side::Bytes(text) = file::limited(&mut kept).ok()? else {
            return None;
        };
        (id_of(dir, &text)? == id).then_some(text)
    }

    /// Where the text of the blob `id` is kept; `None` when it is no blob id.
    fn at(&self, id: &str) -> Option<PathBuf> {
        is_id(id).then(|| self.dir.join(id))
    }

    /// Copies the file `path` of `files` as the `n`th copy of a marking, when it is text the
    /// viewer shows and within the bytes `left`, which it then takes.
    fn copy(
        &self,
        files: &mut PlainFiles,
        (n, path): (usize, &str),
        left: &AtomicU64,
    ) -> Option<String> {
        let read = file::limited(&mut files.open(Path::new(path)).ok()?).ok()?;
        let text = file::text(&read).ok()??;
        let size = text.len() as u64;
        left.try_update(Relaxed, Relaxed, |left| left.checked_sub(size))
            .ok()?;
        let copy = self.dir.join(format!("copy-{n}"));
        let mut options = std::fs::File::options();
        let options = mode::private(options.write(true).create(true).truncate(true));
        let mut to = options.open(&copy).ok()?;
        to.write_all(text.as_bytes()).ok()?;
        copy.to_str().map(str::to_owned)
    }
}

impl Held<'_> {
    /// The blob ids of the files `paths` of the worktree at `dir` as they are now ([`hash`]),
    /// the text of each kept under its id where it can be.
    pub fn keep(&self, dir: &Path, paths: &[&str]) -> io::Result<Vec<String>> {
        let texts = self.texts;
        let root = crate::paths::canonical(dir)?;
        mode::folder(std::fs::DirBuilder::new().recursive(true), 0o700).create(&texts.dir)?;
        let left = AtomicU64::new(texts.batch);
        let mut copies: Vec<(usize, Option<String>)> =
            (0..paths.len()).map(|n| (n, None)).collect();
        share(&mut copies, |copies| {
            let mut files = PlainFiles::new(&root).ok();
            for (n, copy) in copies {
                *copy =
                    (files.as_mut()).and_then(|files| texts.copy(files, (*n, paths[*n]), &left));
            }
        });
        let read: Vec<&str> = (copies.iter())
            .map(|(n, copy)| copy.as_deref().unwrap_or(paths[*n]))
            .collect();
        let ids = hash(dir, &read)?;
        let mut kept: Vec<(String, PathBuf)> = (ids.iter().zip(copies))
            .filter_map(|(id, (_, copy))| copy.zip(texts.at(id)))
            .collect();
        share(&mut kept, |kept| {
            for (copy, at) in kept {
                // One that cannot be moved is not kept: its file has no offer.
                let _ = std::fs::rename(copy, at);
            }
        });
        Ok(ids)
    }

    /// Drops every text not `named` (all are, when it is `None`: the marks cannot be told) or
    /// marked longer than [`AGE`] ago, then the least recently marked past the cap. Only files
    /// named as this module names them ([`is_ours`]): the folder may hold another's.
    pub fn clean(&self, named: Option<&HashSet<String>>) {
        self.clean_at(named, SystemTime::now());
    }

    fn clean_at(&self, named: Option<&HashSet<String>>, now: SystemTime) {
        let entries = std::fs::read_dir(&self.texts.dir).into_iter().flatten();
        let ours = (entries.filter_map(Result::ok))
            .filter(|entry| is_ours(&entry.file_name().to_string_lossy()));
        let (kept, gone): (Vec<_>, Vec<_>) = ours.partition(|entry| {
            let marked = entry.metadata().and_then(|meta| meta.modified());
            let age = marked.ok().and_then(|at| now.duration_since(at).ok());
            age.is_none_or(|age| age <= AGE)
                && named.is_none_or(|named| named.contains(&*entry.file_name().to_string_lossy()))
        });
        for entry in gone {
            let _ = std::fs::remove_file(entry.path());
        }
        let mut kept: Vec<(SystemTime, u64, PathBuf)> = (kept.iter())
            .filter_map(|entry| {
                let meta = entry.metadata().ok()?;
                let marked = meta.modified().unwrap_or(UNIX_EPOCH);
                Some((marked, meta.len(), entry.path()))
            })
            .collect();
        kept.sort();
        let mut size: u64 = kept.iter().map(|(_, len, _)| len).sum();
        for (_, len, at) in kept {
            if size <= self.texts.cap {
                break;
            }
            let _ = std::fs::remove_file(at);
            size -= len;
        }
    }
}

/// Runs `work` on every one of `items`, a share of them on each of at most [`THREADS`] threads.
/// The share of a thread that cannot start is left as it is.
fn share<T: Send>(items: &mut [T], work: impl Fn(&mut [T]) + Sync) {
    let size = items.len().div_ceil(THREADS).max(SHARE);
    std::thread::scope(|scope| {
        for items in items.chunks_mut(size) {
            let _ = std::thread::Builder::new().spawn_scoped(scope, || work(items));
        }
    });
}

/// Whether `id` is a blob id (SHA-1 or SHA-256), as git prints it: never a path.
pub fn is_id(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether `name` is one this module gives a file: a text's id, or a marking's copy.
fn is_ours(name: &str) -> bool {
    let copy = name.strip_prefix("copy-");
    let copy = copy.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    copy || is_id(name)
}

/// The blob id of `text`, by the git of the worktree at `dir` (no filter).
pub fn id_of(dir: &Path, text: &[u8]) -> Option<String> {
    let id = git::output_with(dir, &["hash-object", "--stdin"], text).ok()?;
    Some(String::from_utf8_lossy(id.trim_ascii()).into_owned())
}

/// The blob id of each of the files `paths` (relative to the worktree at `dir`, or absolute),
/// in order, by their bytes on disk (no filter). Git fails as a whole on one it cannot read.
pub fn hash(dir: &Path, paths: &[&str]) -> io::Result<Vec<String>> {
    let input: String = paths.iter().map(|path| format!("{path}\n")).collect();
    let args = ["hash-object", "--no-filters", "--stdin-paths"];
    let out = git::output_with(dir, &args, input.as_bytes())?;
    let out = String::from_utf8_lossy(&out);
    Ok(out.lines().map(str::to_owned).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::health::tests::run;

    struct Kept {
        _tmp: tempfile::TempDir,
        /// The worktree.
        dir: PathBuf,
        texts: SeenTexts,
    }

    impl Kept {
        fn new(batch: u64, cap: u64) -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let top = crate::paths::canonical(tmp.path()).unwrap();
            let dir = top.join("r");
            std::fs::create_dir(&dir).unwrap();
            run(&dir, &["init", "-q", "-b", "main"]);
            let texts = SeenTexts::new(top.join("hive/seen"), batch, cap);
            Self {
                _tmp: tmp,
                dir,
                texts,
            }
        }

        fn write(&self, name: &str, text: impl AsRef<[u8]>) {
            std::fs::write(self.dir.join(name), text).unwrap();
        }

        fn keep(&self, paths: &[&str]) -> Vec<String> {
            let ids = self.texts.hold().keep(&self.dir, paths).unwrap();
            // What is kept or not, a file's id is git's of it.
            assert_eq!(ids, hash(&self.dir, paths).unwrap());
            ids
        }

        fn read(&self, id: &str) -> Option<Vec<u8>> {
            self.texts.read(&self.dir, id)
        }

        /// The files in the folder.
        fn files(&self) -> Vec<String> {
            let mut names: Vec<String> = (std::fs::read_dir(&self.texts.dir).unwrap())
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }

        /// Sets when the text `id` was marked, in seconds.
        fn marked(&self, id: &str, seconds: u64) {
            let kept = std::fs::File::options()
                .write(true)
                .open(self.texts.dir.join(id))
                .unwrap();
            kept.set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
                .unwrap();
        }
    }

    #[test]
    fn a_text_is_kept_byte_for_byte_under_its_blob_id() {
        let kept = Kept::new(BATCH_LIMIT, SIZE_CAP);
        // A filter that would change the line ends never runs.
        kept.write(".gitattributes", "* text=auto eol=lf\n");
        kept.write("crlf", "a\r\nb\r\n");
        kept.write("same", "a\r\nb\r\n");
        kept.write("empty", "");
        let ids = kept.keep(&["crlf", "same", "empty"]);
        assert_eq!(ids[0], ids[1]);
        assert_eq!(kept.read(&ids[0]).unwrap(), b"a\r\nb\r\n");
        assert_eq!(kept.read(&ids[2]).unwrap(), b"");
        // Equal texts once, and no copy left.
        let mut expected = vec![ids[0].clone(), ids[2].clone()];
        expected.sort();
        assert_eq!(kept.files(), expected);
        assert!(kept.texts.has(&ids[0]));
        // The file changing after keeps it.
        kept.write("crlf", "other");
        kept.write("same", "other");
        assert_eq!(kept.read(&ids[0]).unwrap(), b"a\r\nb\r\n");
        #[cfg(unix)]
        {
            let mode = |at: &Path| mode::of(&at.metadata().unwrap()) & 0o777;
            assert_eq!(mode(&kept.texts.dir), 0o700);
            assert_eq!(mode(&kept.texts.dir.join(&ids[0])), 0o600);
        }
    }

    #[test]
    fn only_texts_the_viewer_shows_are_kept() {
        let kept = Kept::new(BATCH_LIMIT, SIZE_CAP);
        let limit = file::TEXT_LIMIT as usize;
        kept.write("nul", b"a\0b");
        kept.write("latin", b"caf\xe9");
        kept.write("large", vec![b'a'; limit + 1]);
        kept.write("most", vec![b'b'; limit]);
        let ids = kept.keep(&["nul", "latin", "large", "most"]);
        assert_eq!(kept.files(), [ids[3].as_str()]);
        assert_eq!(kept.read(&ids[3]).unwrap().len(), limit);
        assert!(!kept.texts.has(&ids[0]));
        assert_eq!(kept.read(&ids[0]), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_worktree_is_never_copied() {
        let kept = Kept::new(BATCH_LIMIT, SIZE_CAP);
        let secret = kept.dir.with_file_name("secret");
        std::fs::create_dir(&secret).unwrap();
        std::fs::write(secret.join("key"), "secret").unwrap();
        std::os::unix::fs::symlink(secret.join("key"), kept.dir.join("file")).unwrap();
        std::os::unix::fs::symlink(&secret, kept.dir.join("folder")).unwrap();
        kept.keep(&["file", "folder/key"]);
        assert!(kept.files().is_empty());
    }

    #[test]
    fn a_marking_keeps_at_most_its_bytes() {
        let kept = Kept::new(5, SIZE_CAP);
        kept.write("a", "aaa");
        kept.write("b", "bbb");
        kept.write("c", "cc");
        kept.write("d", "d");
        // `b` does not fit after `a`; `c` still does, and takes the last byte.
        let ids = kept.keep(&["a", "b", "c", "d"]);
        let has: Vec<bool> = ids.iter().map(|id| kept.texts.has(id)).collect();
        assert_eq!(has, [true, false, true, false]);
        // The next marking has its own.
        assert!(kept.texts.has(&kept.keep(&["b"])[0]));
    }

    #[test]
    fn what_is_not_named_goes_then_the_oldest_past_the_cap() {
        let kept = Kept::new(BATCH_LIMIT, 6);
        // What is marked from here on is, to this clock, not old.
        let now = UNIX_EPOCH + Duration::from_secs(50);
        let clean = |named: Option<&HashSet<String>>| kept.texts.hold().clean_at(named, now);
        // Nothing kept yet, not even the folder.
        clean(None);
        for (name, text) in [("a", "aaa"), ("b", "bb"), ("c", "c"), ("d", "dddd")] {
            kept.write(name, text);
        }
        let ids = kept.keep(&["a", "b", "c", "d"]);
        std::fs::write(kept.texts.dir.join("copy-9"), "left").unwrap();
        for (id, at) in ids.iter().zip([20, 10, 30, 40]) {
            kept.marked(id, at);
        }
        let has = || -> Vec<bool> { ids.iter().map(|id| kept.texts.has(id)).collect() };
        let named = |n: &[usize]| Some(n.iter().map(|&n| ids[n].clone()).collect::<HashSet<_>>());
        // 10 bytes: `b`, then `a`, the least recently marked, leave 5.
        clean(named(&[0, 1, 2, 3]).as_ref());
        assert_eq!(has(), [false, false, true, true]);
        assert_eq!(kept.files().len(), 2);
        // At the cap, all stay; marked again, `c` is the newest.
        kept.write("e", "e");
        let again = kept.keep(&["e", "c"]);
        clean(None);
        assert_eq!(kept.files().len(), 3);
        kept.write("f", "f");
        kept.keep(&["f"]);
        clean(None);
        assert_eq!(has(), [false, false, true, false]);
        assert!(kept.texts.has(&again[0]));
        clean(Some(&HashSet::new()));
        assert!(kept.files().is_empty());
    }

    #[test]
    fn a_text_goes_once_it_was_marked_too_long_ago() {
        let kept = Kept::new(BATCH_LIMIT, SIZE_CAP);
        for name in ["now", "old", "older", "later"] {
            kept.write(name, name);
        }
        let ids = kept.keep(&["now", "old", "older", "later"]);
        let day = 24 * 60 * 60;
        for (id, at) in ids.iter().zip([10 * day, 3 * day, 3 * day - 1, 11 * day]) {
            kept.marked(id, at);
        }
        // Seven days is still kept; a clock set back drops nothing. Named or not known.
        let named: HashSet<String> = ids.iter().cloned().collect();
        let now = UNIX_EPOCH + Duration::from_secs(10 * day);
        kept.texts.hold().clean_at(Some(&named), now);
        let has: Vec<bool> = ids.iter().map(|id| kept.texts.has(id)).collect();
        assert_eq!(has, [true, true, false, true]);
        kept.texts
            .hold()
            .clean_at(None, now + Duration::from_secs(1));
        let has: Vec<bool> = ids.iter().map(|id| kept.texts.has(id)).collect();
        assert_eq!(has, [true, false, false, true]);
    }

    #[test]
    fn files_hive_did_not_make_are_left_alone() {
        // A cap of nothing: every text of Hive's goes.
        let kept = Kept::new(BATCH_LIMIT, 0);
        kept.write("a", "text");
        kept.keep(&["a"]);
        let others = ["Copy-1", "copy-", "copy-1x", "copy1", "notes.txt"];
        for name in others.iter().chain(&["copy-12"]) {
            let at = kept.texts.dir.join(name);
            std::fs::write(&at, "theirs").unwrap();
            let old = std::fs::File::options().write(true).open(at).unwrap();
            old.set_modified(UNIX_EPOCH).unwrap();
        }
        kept.texts.hold().clean(Some(&HashSet::new()));
        assert_eq!(kept.files(), others);
        kept.texts.hold().clean(None);
        assert_eq!(kept.files(), others);
    }

    #[test]
    fn many_items_are_shared_among_a_few_threads() {
        for (items, shares) in [(0, 0), (1, 1), (64, 1), (65, 2), (512, 8), (5000, 8)] {
            let mut done = vec![0; items];
            let threads = std::sync::Mutex::new(Vec::new());
            share(&mut done, |items| {
                threads.lock().unwrap().push(items.len());
                items.iter_mut().for_each(|item| *item += 1);
            });
            assert!(done.iter().all(|n| *n == 1), "{items}");
            assert_eq!(threads.lock().unwrap().len(), shares, "{items}");
        }
    }

    #[test]
    fn a_damaged_or_missing_text_is_none() {
        let kept = Kept::new(BATCH_LIMIT, SIZE_CAP);
        kept.write("a", "text");
        let id = kept.keep(&["a"]).remove(0);
        let at = kept.texts.dir.join(&id);
        std::fs::write(&at, "tex").unwrap();
        assert_eq!(kept.read(&id), None);
        let large = std::fs::File::options().write(true).open(&at).unwrap();
        large.set_len(file::TEXT_LIMIT + 1).unwrap();
        assert_eq!(kept.read(&id), None);
        std::fs::remove_file(&at).unwrap();
        assert_eq!(kept.read(&id), None);
        // Only a blob id names one: nothing outside the folder is read.
        std::fs::write(kept.texts.dir.join("copy-1"), "x").unwrap();
        for other in ["copy-1", "../../r/a", ""] {
            assert!(!kept.texts.has(other), "{other}");
            assert_eq!(kept.read(other), None);
        }
    }

    #[test]
    fn blob_ids_are_sha1_or_sha256_in_lower_case() {
        for (id, ok) in [
            ("0a".repeat(20), true),
            ("9f".repeat(32), true),
            ("a".repeat(41), false),
            ("A".repeat(40), false),
            ("g".repeat(40), false),
            ("/".repeat(40), false),
        ] {
            assert_eq!(is_id(&id), ok, "{id}");
        }
    }
}

use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

use super::super::proof::{INEXACT, UNKNOWN};
use super::super::tests::{files, id, repo, take};
use super::super::{AGE_MS, Turn};
use super::*;
use crate::health::tests::{commit, run};

mod safety;

const NOW: u64 = 10_000;

/// A repository with turns in Hive's store, restored as the service does.
struct Setup {
    tmp: tempfile::TempDir,
    root: PathBuf,
    snapshots: Snapshots,
}

type Listed = Vec<(String, RestoreChange)>;

use RestoreChange::{BringBack, Delete, Write};

fn setup() -> Setup {
    let (tmp, root, snapshots) = repo();
    Setup {
        tmp,
        root,
        snapshots,
    }
}

fn turn(session: &str) -> RestoreFrom {
    RestoreFrom::Turn {
        session: session.into(),
        n: None,
    }
}

fn nobody() -> io::Result<()> {
    Ok(())
}

impl Setup {
    fn at(&self) -> (String, PathBuf) {
        (id(&self.root), self.root.clone())
    }

    fn write(&self, path: &str, bytes: impl AsRef<[u8]>) {
        let path = self.root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn read(&self, path: &str) -> Vec<u8> {
        std::fs::read(self.root.join(path)).unwrap()
    }

    fn gone(&self, path: &str) -> bool {
        self.root.join(path).symlink_metadata().is_err()
    }

    fn remove(&self, path: &str) {
        std::fs::remove_file(self.root.join(path)).unwrap();
    }

    fn take(&self, session: &str) -> Turn {
        take(&self.snapshots, &self.root, session, 1000)
    }

    fn try_plan(&self, from: &RestoreFrom, file: Option<&str>) -> io::Result<Plan> {
        let (id, dir) = self.at();
        self.snapshots
            .plan(Place { dir: &dir, id: &id }, from, file)
    }

    /// The plan's files, and those kept with why.
    fn plan(&self, session: &str) -> (Listed, Vec<(String, String)>) {
        listed(&self.try_plan(&turn(session), None).unwrap())
    }

    fn run(
        &self,
        what: (&RestoreFrom, Option<&str>),
        token: &str,
        may: &dyn Fn() -> io::Result<()>,
    ) -> Result<Done, Failed> {
        let (id, dir) = self.at();
        let at = Place { dir: &dir, id: &id };
        self.snapshots.restore(at, what, token, NOW, may)
    }

    /// Plans, then restores as planned.
    fn restore(&self, from: &RestoreFrom, file: Option<&str>) -> Done {
        let token = self.try_plan(from, file).unwrap().token;
        self.run((from, file), &token, &nobody).unwrap()
    }

    fn undo(&self, save: u64) -> Result<Done, Failed> {
        Ok(self.undo_any(save)?.expect("something to undo"))
    }

    fn undo_any(&self, save: u64) -> Result<Option<Done>, Failed> {
        let (id, dir) = self.at();
        let at = Place { dir: &dir, id: &id };
        self.snapshots.undo(at, save, NOW, &nobody)
    }

    fn saves(&self) -> Vec<SavedFiles> {
        let (id, dir) = self.at();
        self.snapshots.saves(Place { dir: &dir, id: &id }).unwrap()
    }

    fn store(&self) -> Store {
        self.snapshots.store(&Repo::of(&self.root).unwrap()).0
    }

    fn saves_dir(&self) -> PathBuf {
        self.store().saves(&id(&self.root))
    }

    /// The worktree's files, but git's own.
    fn worktree(&self) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
        let mut all = files(&self.root);
        all.retain(|path, _| !path.starts_with(self.root.join(".git")));
        all.into_iter()
            .map(|(path, (bytes, _))| (path, bytes))
            .collect()
    }
}

fn listed(plan: &Plan) -> (Listed, Vec<(String, String)>) {
    let files = plan.files.iter().map(|f| (f.path.clone(), f.change));
    let kept = plan.kept.iter().map(|k| (k.path.clone(), k.why.clone()));
    (files.collect(), kept.collect())
}

fn done(files: u64, save: u64) -> Done {
    Done { files, save }
}

fn named(files: &[(&str, RestoreChange)]) -> Listed {
    files.iter().map(|(p, c)| ((*p).to_owned(), *c)).collect()
}

fn why(path: &str, why: &str) -> Vec<(String, String)> {
    vec![(path.into(), why.into())]
}

fn mode(path: &Path) -> u32 {
    path.symlink_metadata().unwrap().permissions().mode() & 0o7777
}

fn chmod(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn a_worktree_goes_back_to_a_turn_and_an_undo_brings_it_forward_again() {
    let s = setup();
    s.write("kept", "same");
    s.write("changed", "old\n");
    s.write("dir/gone", "g");
    s.write("private", "p");
    chmod(&s.root.join("private"), 0o600);
    s.write("run", "#!/bin/sh\n");
    symlink("changed", s.root.join("link")).unwrap();
    s.write("x.log", "ignored");
    run(&s.root, &["add", "changed"]);
    s.take("s");
    let then = s.worktree();
    s.write("changed", "new\n");
    s.write("private", "p2");
    chmod(&s.root.join("private"), 0o640);
    std::fs::remove_dir_all(s.root.join("dir")).unwrap();
    s.write("added/deep/file", "a");
    chmod(&s.root.join("run"), 0o755);
    std::fs::remove_file(s.root.join("link")).unwrap();
    symlink("kept", s.root.join("link")).unwrap();
    s.write("x.log", "ignored 2");
    commit(&s.root, "b");
    run(&s.root, &["add", "added"]);
    let now = s.worktree();
    let git = files(&s.root.join(".git"));
    let (list, kept) = s.plan("s");
    let expected = [
        ("added/deep/file", Delete),
        // Committed since: the turn is before the commit.
        ("b", Delete),
        ("changed", Write),
        ("dir/gone", BringBack),
        ("link", Write),
        ("private", Write),
        ("run", Write),
    ];
    assert_eq!(list, named(&expected));
    assert!(kept.is_empty(), "{kept:?}");
    let first = s.restore(&turn("s"), None);
    assert_eq!(first, done(7, NOW));
    let mut restored = s.worktree();
    let log = s.root.join("x.log");
    assert_eq!(
        restored.insert(log, b"ignored".to_vec()).unwrap(),
        b"ignored 2"
    );
    assert_eq!(restored, then);
    assert_eq!(
        std::fs::read_link(s.root.join("link")).unwrap(),
        Path::new("changed")
    );
    // Folders left empty go; permissions git does not keep are the file's own now, but for who
    // may run it.
    assert!(s.gone("added"));
    assert_eq!(mode(&s.root.join("private")), 0o640);
    assert_eq!(mode(&s.root.join("run")), 0o644);
    // What is staged, `HEAD` and the rest of git's folder are as they were.
    assert_eq!(files(&s.root.join(".git")), git);
    // Nothing more to restore.
    assert_eq!(s.plan("s"), (vec![], vec![]));
    let undone = s.undo(first.save).unwrap();
    assert_eq!(undone, done(7, NOW + 1));
    assert_eq!(s.worktree(), now);
    assert_eq!(mode(&s.root.join("run")), 0o755);
    assert_eq!(
        std::fs::read_link(s.root.join("link")).unwrap(),
        Path::new("kept")
    );
    // The undo can be undone too, and each is listed, the latest first.
    let saves = s.saves().into_iter().map(|save| (save.id, save.undo));
    assert_eq!(saves.collect::<Vec<_>>(), [(NOW + 1, true), (NOW, false)]);
    assert_eq!(s.saves()[1].files.total, 7);
    assert_eq!(s.saves()[1].files.paths[0], "added/deep/file");
    assert_eq!(s.undo(undone.save).unwrap(), done(7, NOW + 2));
    assert_eq!(s.read("changed"), b"old\n");
    // Undone already: there is nothing left to do.
    assert_eq!(s.undo_any(undone.save), Ok(None));
    // No file of Hive's is left in the worktree.
    let names = s.worktree().into_keys();
    assert!(
        names
            .into_iter()
            .all(|p| !p.to_string_lossy().contains(".hive-restore"))
    );
}

#[test]
fn one_file_goes_back_alone_with_the_name_it_had() {
    let s = setup();
    let long = "line\n".repeat(50);
    s.write("a", "a1");
    s.write("b", "b1");
    s.write("before", &long);
    s.take("s");
    s.write("a", "a2");
    s.write("b", "b2");
    std::fs::rename(s.root.join("before"), s.root.join("after")).unwrap();
    let one = |file: &str| listed(&s.try_plan(&turn("s"), Some(file)).unwrap()).0;
    assert_eq!(one("a"), named(&[("a", Write)]));
    assert_eq!(
        one("after"),
        named(&[("after", Delete), ("before", BringBack)])
    );
    assert_eq!(one("nothing"), vec![]);
    s.restore(&turn("s"), Some("a"));
    assert_eq!((s.read("a"), s.read("b")), (b"a1".to_vec(), b"b2".to_vec()));
    let renamed = s.restore(&turn("s"), Some("after"));
    assert_eq!(s.read("before"), long.as_bytes());
    assert!(s.gone("after"));
    // From what the restore replaced, whole or one file, with a plan of its own.
    let save = RestoreFrom::Save { id: renamed.save };
    let (list, _) = listed(&s.try_plan(&save, None).unwrap());
    assert_eq!(list, named(&[("before", Delete), ("after", BringBack)]));
    s.restore(&save, Some("after"));
    assert_eq!((s.gone("after"), s.gone("before")), (false, false));
    // The one still not as it was.
    let (list, _) = listed(&s.try_plan(&save, None).unwrap());
    assert_eq!(list, named(&[("before", Delete)]));
}

/// The coordinator's first trap: git converts these as it stores them, even with the filter
/// drivers off, so their blobs are not the files.
#[test]
fn a_file_git_does_not_keep_byte_for_byte_is_left_and_named() {
    let s = setup();
    s.write(
        ".gitattributes",
        "* text=auto\n*.bat text eol=crlf\n*.id ident\n*.u16 working-tree-encoding=UTF-16LE\n*.bin -text\n",
    );
    s.write("dos.txt", "a\r\nb\r\n");
    s.write("run.bat", "x\r\n");
    s.write("v.id", "$Id: 0123456789012345678901234567890123456789 $\n");
    s.write("wide.u16", "a\0b\0\n\0");
    s.write("raw.bin", "a\r\n\0b\r\n");
    s.write("unix.txt", "a\nb\n");
    let taken = s.take("s");
    assert!(taken.proof.is_some());
    let changed = [
        "dos.txt", "run.bat", "v.id", "wide.u16", "raw.bin", "unix.txt",
    ];
    for path in changed {
        s.write(path, "2\n");
    }
    let (list, kept) = s.plan("s");
    assert_eq!(list, named(&[("raw.bin", Write), ("unix.txt", Write)]));
    let names = ["dos.txt", "run.bat", "v.id", "wide.u16"];
    let expected: Vec<_> = names.iter().flat_map(|name| why(name, INEXACT)).collect();
    assert_eq!(kept, expected);
    let first = s.restore(&turn("s"), None);
    assert_eq!(s.read("raw.bin"), b"a\r\n\0b\r\n");
    assert_eq!(
        (s.read("unix.txt"), s.read("dos.txt")),
        (b"a\nb\n".to_vec(), b"2\n".to_vec())
    );
    // What the restore replaced is kept byte for byte, whatever git would do with it.
    s.undo(first.save).unwrap();
    s.write("unix.txt", "a\r\nb\r\n");
    // The same to git, not on the disk.
    assert_eq!(
        s.plan("s").0,
        named(&[("raw.bin", Write), ("unix.txt", Write)])
    );
    let second = s.restore(&turn("s"), Some("unix.txt"));
    assert_eq!(s.read("unix.txt"), b"a\nb\n");
    s.undo(second.save).unwrap();
    assert_eq!(s.read("unix.txt"), b"a\r\nb\r\n");
}

/// What git would make of a file now does not matter: its bytes then are known.
#[test]
fn an_exact_file_comes_back_exact_whatever_git_converts_now() {
    let s = setup();
    s.write("f.txt", "1\n");
    s.take("s");
    s.write("f.txt", "2\n");
    let attributes = "* text eol=crlf\nf.txt working-tree-encoding=ISO-8859-1\n";
    s.write(".gitattributes", attributes);
    let (list, kept) = s.plan("s");
    let expected = [(".gitattributes", Delete), ("f.txt", Write)];
    assert_eq!((list, kept), (named(&expected), vec![]));
    s.restore(&turn("s"), None);
    assert_eq!(s.read("f.txt"), b"1\n");
}

#[test]
fn a_turn_that_proves_nothing_only_names_what_differs() {
    let s = setup();
    s.write("a", "1");
    s.write("b", "1");
    s.write("c", "1");
    s.take("s");
    s.write("a", "2");
    s.remove("b");
    s.write("new", "2");
    let mut record = s.store().read();
    record.turns[0].proof = None;
    s.store().write(&record).unwrap();
    let left = ["a", "b", "new"].map(|path| why(path, UNKNOWN));
    assert_eq!(s.plan("s"), (vec![], left.concat()));
    // Nor one that is no longer kept, of any session, nor a restore's that is not.
    let other = RestoreFrom::Turn {
        session: "s".into(),
        n: Some(9),
    };
    for from in [turn("gone"), other] {
        let refused = s.try_plan(&from, None).unwrap_err();
        assert_eq!(refused.to_string(), NOT_KEPT);
    }
    let refused = s.try_plan(&RestoreFrom::Save { id: 7 }, None).unwrap_err();
    let gone = "What this restore replaced is no longer kept";
    assert_eq!(refused.to_string(), gone);
    assert_eq!(s.undo(7).unwrap_err().message, gone);
}

#[test]
fn a_restore_does_only_what_its_plan_said() {
    let s = setup();
    s.write("a", "1");
    s.write("b", "1");
    s.take("s");
    s.write("a", "2");
    let from = turn("s");
    let token = s.try_plan(&from, None).unwrap().token;
    let same = s.try_plan(&from, None).unwrap().token;
    assert_eq!(token, same);
    let refused = |what, token: &str| s.run(what, token, &nobody).unwrap_err();
    let changed = Failed {
        message: CHANGED.into(),
        files: 0,
        save: None,
    };
    // Another file than the one planned, another file changed, and the same one changed again.
    assert_eq!(refused((&from, Some("a")), &token), changed);
    s.write("b", "2");
    assert_eq!(refused((&from, None), &token), changed);
    let token = s.try_plan(&from, None).unwrap().token;
    s.write("a", "3");
    assert_eq!(refused((&from, None), &token), changed);
    assert_eq!((s.read("a"), s.read("b")), (b"3".to_vec(), b"2".to_vec()));
    // Another turn, whose files are the same.
    s.take("t");
    s.write("a", "4");
    let token = s.try_plan(&turn("t"), Some("a")).unwrap().token;
    assert_eq!(refused((&from, Some("a")), &token), changed);
    assert_eq!(s.saves(), vec![]);
    assert!(!s.saves_dir().exists());
}

#[test]
fn nothing_is_touched_when_a_restore_may_not_start_or_cannot_save_first() {
    let s = setup();
    s.write("a", "1");
    s.take("s");
    s.write("a", "2");
    let from = turn("s");
    let token = s.try_plan(&from, None).unwrap().token;
    let works = || Err(io::Error::other("an agent works"));
    let refused = s.run((&from, None), &token, &works).unwrap_err();
    let nothing = |message: &str| Failed {
        message: message.into(),
        files: 0,
        save: None,
    };
    assert_eq!(refused, nothing("an agent works"));
    assert_eq!(s.saves(), vec![]);
    // Nowhere to save what it replaces.
    let saves = s.store().dir.join("saves");
    let _ = std::fs::remove_dir_all(&saves);
    std::fs::write(&saves, "").unwrap();
    let refused = s.run((&from, None), &token, &nobody).unwrap_err();
    assert_eq!((refused.files, refused.save), (0, None));
    assert_eq!(s.read("a"), b"2");
    std::fs::remove_file(&saves).unwrap();
    // A file that cannot be read cannot be saved.
    s.write("b", "2");
    chmod(&s.root.join("a"), 0o200);
    let refused = s.try_plan(&from, None);
    assert!(refused.is_err());
    chmod(&s.root.join("a"), 0o644);
    assert_eq!(s.read("a"), b"2");
}

#[test]
fn a_restore_that_stops_half_way_says_so_and_its_undo_puts_back_what_it_changed() {
    let s = setup();
    s.write("a", "1");
    s.write("locked/b", "1");
    s.write("z", "1");
    s.take("s");
    for path in ["a", "locked/b", "z"] {
        s.write(path, "22");
    }
    s.write("0new", "n");
    let locked = s.root.join("locked");
    chmod(&locked, 0o500);
    let from = turn("s");
    let token = s.try_plan(&from, None).unwrap().token;
    let stopped = s.run((&from, None), &token, &nobody).unwrap_err();
    chmod(&locked, 0o755);
    let expected = "Stopped at locked/b, after 2 of 4 files: Permission denied (os error 13)";
    assert_eq!(stopped.message, expected);
    assert_eq!((stopped.files, stopped.save), (2, Some(NOW)));
    // Half of it is restored, and listed as what can come back.
    let there = || (s.gone("0new"), s.read("a"), s.read("locked/b"), s.read("z"));
    let (one, two) = (b"1".to_vec(), b"22".to_vec());
    assert_eq!(there(), (true, one, two.clone(), two.clone()));
    assert_eq!(s.saves()[0].files.total, 2);
    assert_eq!(s.undo(NOW).unwrap(), done(2, NOW + 1));
    assert_eq!(there(), (false, two.clone(), two.clone(), two));
    // One that stops at its first file changed nothing, so it leaves nothing to undo.
    let token = s.try_plan(&from, Some("locked/b")).unwrap().token;
    chmod(&locked, 0o500);
    let stopped = s
        .run((&from, Some("locked/b")), &token, &nobody)
        .unwrap_err();
    chmod(&locked, 0o755);
    assert_eq!((stopped.files, stopped.save), (0, None));
    assert_eq!(s.saves().len(), 2);
}

#[test]
fn an_undo_never_loses_what_was_done_since() {
    let s = setup();
    s.write("a", "1");
    s.write("b", "1");
    s.take("s");
    s.write("a", "2");
    s.write("b", "2");
    let first = s.restore(&turn("s"), None);
    let refused = |s: &Setup| {
        let refused = s.undo(first.save).unwrap_err();
        assert_eq!((refused.files, refused.save), (0, None));
        refused.message
    };
    let changed = "b changed since the restore: its undo would lose that. The turn history can \
                   still put back what the restore replaced";
    s.write("b", "3");
    assert_eq!(refused(&s), changed);
    // As long as the restored content, with other bytes, or other permissions.
    s.write("b", "1");
    chmod(&s.root.join("b"), 0o600);
    assert_eq!(refused(&s), changed);
    s.remove("b");
    symlink("a", s.root.join("b")).unwrap();
    assert_eq!(refused(&s), changed);
    s.remove("b");
    assert_eq!(refused(&s), changed);
    assert_eq!(s.read("a"), b"1");
    // With a plan the user confirms, it still can.
    let save = RestoreFrom::Save { id: first.save };
    let (list, _) = listed(&s.try_plan(&save, None).unwrap());
    assert_eq!(list, named(&[("a", Write), ("b", BringBack)]));
    s.restore(&save, None);
    assert_eq!((s.read("a"), s.read("b")), (b"2".to_vec(), b"2".to_vec()));
}

#[test]
fn an_undo_does_not_write_over_what_took_a_files_place() {
    let s = setup();
    s.write("d/f", "1");
    s.take("s");
    std::fs::remove_dir_all(s.root.join("d")).unwrap();
    s.write("d", "file");
    let first = s.restore(&turn("s"), None);
    assert_eq!(s.read("d/f"), b"1");
    // The folder it would remove to put the file back holds something else now.
    s.write("d/mine", "m");
    let refused = s.undo(first.save).unwrap_err();
    assert_eq!(refused.message, "Cannot undo: d: a folder is in its place");
    s.remove("d/mine");
    s.undo(first.save).unwrap();
    assert_eq!(s.read("d"), b"file");
}

#[test]
fn files_and_folders_trade_places_when_nothing_else_is_in_them() {
    let s = setup();
    s.write("file", "f");
    s.write("folder/a", "a");
    s.write("folder/deep/b", "b");
    s.write("other", "o");
    s.write("empty", "e");
    s.take("s");
    s.remove("file");
    s.write("file/x", "x");
    s.write("file/deep/y", "y");
    std::fs::remove_dir_all(s.root.join("folder")).unwrap();
    s.write("folder", "now a file");
    s.remove("other");
    s.write("other/x", "x");
    s.write("other/kept.log", "ignored");
    s.remove("empty");
    std::fs::create_dir_all(s.root.join("empty/in")).unwrap();
    let (list, kept) = s.plan("s");
    let expected = [
        ("file/deep/y", Delete),
        ("file/x", Delete),
        ("folder", Delete),
        ("other/x", Delete),
        ("file", BringBack),
        ("folder/a", BringBack),
        ("folder/deep/b", BringBack),
    ];
    assert_eq!(list, named(&expected));
    let place = "a folder is in its place";
    assert_eq!(kept, [why("empty", place), why("other", place)].concat());
    s.restore(&turn("s"), None);
    assert_eq!(s.read("file"), b"f");
    assert_eq!(
        (s.read("folder/a"), s.read("folder/deep/b")),
        (b"a".to_vec(), b"b".to_vec())
    );
    // The ignored file, in the way, is not lost.
    assert_eq!(s.read("other/kept.log"), b"ignored");
}

#[test]
fn an_ignored_file_is_never_touched() {
    let s = setup();
    s.write("later", "1");
    s.write("sub/.gitignore", "*.tmp\n");
    s.write("place", "1");
    s.write("gone.txt", "1");
    s.write("sub/work.tmp", "w");
    s.take("s");
    s.remove("gone.txt");
    // New, then both ignored and tracked.
    s.write("forced.log2", "f");
    s.plan("s");
    run(&s.root, &["add", "forced.log2"]);
    // Ignored since, though the turn has it; ignored then, no longer.
    s.write("later", "2");
    s.remove("sub/.gitignore");
    s.write("sub/new.tmp", "n");
    s.write(".gitignore", "ignored/\n*.log*\nlater\nplace\ngone.txt\n");
    s.remove("place");
    s.write("place/in", "i");
    let (list, kept) = s.plan("s");
    let expected = [
        // It would have been ignored then, and was not there.
        ("sub/new.tmp", Delete),
        (".gitignore", Write),
        // Not there: nothing of it can be lost.
        ("gone.txt", BringBack),
        ("sub/.gitignore", BringBack),
    ];
    assert_eq!(list, named(&expected));
    let names = ["forced.log2", "later", "place"];
    let mut expected: Vec<_> = names.iter().flat_map(|n| why(n, IGNORED)).collect();
    // Not known to be new.
    expected.extend(why("sub/work.tmp", UNSEEN));
    assert_eq!(kept, expected);
    let first = s.restore(&turn("s"), None);
    assert_eq!(
        (s.read("later"), s.read("sub/work.tmp")),
        (b"2".to_vec(), b"w".to_vec())
    );
    // A file its undo would delete that is ignored now is left by the history's restore.
    s.write(".gitignore", "gone.txt\n");
    let (_, kept) = listed(
        &s.try_plan(&RestoreFrom::Save { id: first.save }, None)
            .unwrap(),
    );
    assert_eq!(kept, why("gone.txt", IGNORED));
}

#[test]
fn no_link_leads_a_restore_out_of_the_worktree() {
    let s = setup();
    let outside = s.tmp.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("f"), "theirs").unwrap();
    s.write("d/f", "1");
    s.write("l", "1");
    s.take("s");
    std::fs::remove_dir_all(s.root.join("d")).unwrap();
    symlink(&outside, s.root.join("d")).unwrap();
    s.remove("l");
    symlink(outside.join("f"), s.root.join("l")).unwrap();
    // Each link is replaced itself.
    let (list, _) = s.plan("s");
    assert_eq!(
        list,
        named(&[("d", Delete), ("d/f", BringBack), ("l", Write)])
    );
    let first = s.restore(&turn("s"), None);
    assert_eq!((s.read("d/f"), s.read("l")), (b"1".to_vec(), b"1".to_vec()));
    s.undo(first.save).unwrap();
    assert_eq!(std::fs::read_link(s.root.join("d")).unwrap(), outside);
    // One that stays, ignored, is in the way of what was past it.
    s.write(".git/info/exclude", "d\n");
    let (_, kept) = s.plan("s");
    let expected = [why("d", IGNORED), why("d/f", "d is in its way")].concat();
    assert_eq!(kept, expected);
    s.restore(&turn("s"), None);
    assert_eq!(std::fs::read(outside.join("f")).unwrap(), b"theirs");
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 1);
}

#[test]
fn a_nested_repository_is_left_whole() {
    let s = setup();
    let nested = s.root.join("nested");
    s.write("nested/f", "1");
    s.write("sub/g", "1");
    s.take("s");
    // One in the folder of the turn's files, which Hive's index still knows file by file, and one
    // git takes as a repository of its own.
    let new = s.root.join("new");
    for dir in [&nested, &new] {
        std::fs::create_dir_all(dir).unwrap();
        run(dir, &["init", "-q", "-b", "main"]);
        commit(dir, "own");
    }
    let (list, kept) = s.plan("s");
    assert!(list.is_empty(), "{list:?}");
    let names: Vec<&str> = kept.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["nested/own", "new"]);
    assert_eq!(kept[0].1, "nested is in its way");
    assert_eq!(kept[1].1, "it is a repository of its own");
    assert!(nested.join("own").exists() && new.join("own").exists());
    // Nor is a file of the turn brought back into it.
    s.remove("nested/f");
    assert_eq!(s.plan("s").1[0], why("nested/f", "nested is in its way")[0]);
}

#[test]
fn nothing_is_restored_while_git_is_in_the_middle_of_something() {
    let s = setup();
    s.write("a", "1");
    s.take("s");
    s.write("a", "2");
    let first = s.restore(&turn("s"), None);
    let git = s.root.join(".git");
    let states = [
        ("MERGE_HEAD", "A merge"),
        ("rebase-merge", "A rebase"),
        ("rebase-apply", "A rebase"),
        ("CHERRY_PICK_HEAD", "A cherry-pick"),
        ("REVERT_HEAD", "A revert"),
        ("sequencer", "A cherry-pick or a revert of several commits"),
    ];
    for (name, what) in states {
        std::fs::write(git.join(name), "").unwrap();
        let refused = s.try_plan(&turn("s"), None).unwrap_err().to_string();
        assert_eq!(
            refused,
            format!("{what} is in progress in this worktree: finish it first")
        );
        assert_eq!(s.undo(first.save).unwrap_err().message, refused);
        std::fs::remove_file(git.join(name)).unwrap();
    }
    // A stash's conflict leaves none of these.
    commit(&s.root, "c");
    run(&s.root, &["checkout", "-q", "-b", "other"]);
    std::fs::write(s.root.join("c"), "theirs").unwrap();
    run(&s.root, &["stash", "-q"]);
    std::fs::write(s.root.join("c"), "ours").unwrap();
    run(&s.root, &["commit", "-qam", "ours"]);
    let popped = git::output(&s.root, &["stash", "pop", "-q"], &[0, 1]);
    assert!(popped.is_ok());
    let refused = s.try_plan(&turn("s"), None).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "Some files have conflicts to resolve in this worktree: resolve them first"
    );
}

#[test]
fn a_file_too_large_or_hidden_from_git_is_left_and_named() {
    let s = setup();
    s.write("large", "small");
    s.write("hidden", "1");
    s.write("both", "1");
    run(&s.root, &["add", "hidden"]);
    commit(&s.root, "c");
    run(&s.root, &["update-index", "--skip-worktree", "hidden"]);
    s.take("s");
    let large = std::fs::File::create(s.root.join("large")).unwrap();
    // Sparse: it takes no room, though git hashes it.
    large.set_len(FILE_LIMIT + 1).unwrap();
    s.write("both", "2");
    let (list, kept) = s.plan("s");
    assert_eq!(list, named(&[("both", Write)]));
    assert_eq!(kept, why("large", TOO_LARGE));
    run(&s.root, &["add", "both"]);
    // Hidden, or assumed unchanged, git does not see it change; Hive does, and leaves it.
    s.write("hidden", "2");
    run(&s.root, &["update-index", "--assume-unchanged", "both"]);
    let (list, kept) = s.plan("s");
    assert_eq!(list, vec![]);
    let hidden = |path| why(path, "git was told not to look at its changes");
    let expected = [hidden("both"), hidden("hidden"), why("large", TOO_LARGE)];
    assert_eq!(kept, expected.concat());
}

#[test]
fn a_blob_that_is_gone_or_too_large_is_named_never_deleted() {
    let s = setup();
    s.write("lost", "lost bytes");
    s.write("large", "");
    let large = std::fs::File::create(s.root.join("large")).unwrap();
    large.set_len(FILE_LIMIT + 1).unwrap();
    // As large as one may be.
    let most = std::fs::File::create(s.root.join("most")).unwrap();
    most.set_len(FILE_LIMIT).unwrap();
    let taken = s.take("s");
    s.write("most", "now small");
    s.write("lost", "new");
    s.write("large", "now small");
    let ls = args(&["ls-tree", &taken.tree, "lost"]);
    let out = String::from_utf8(s.store().git(&ls, &[]).unwrap()).unwrap();
    let oid = out.split([' ', '\t']).nth(2).unwrap().to_owned();
    std::fs::remove_file(s.store().objects().join(&oid[..2]).join(&oid[2..])).unwrap();
    let (list, kept) = s.plan("s");
    assert_eq!(list, named(&[("most", Write)]));
    let lost = why("lost", "its content is no longer kept");
    assert_eq!(kept, [why("large", TOO_LARGE), lost].concat());
    assert_eq!(s.read("lost"), b"new");
}

#[test]
fn a_name_that_is_not_text_is_left() {
    let s = setup();
    s.take("s");
    // APFS refuses such a name, so the tree is made by hand.
    let store = s.store();
    let blob = store
        .git(&args(&["hash-object", "-w", "--stdin"]), b"x")
        .unwrap();
    let line = [b"100644 blob ", blob.trim_ascii(), b"\tn\xff\0"].concat();
    let tree = store.git(&args(&["mktree", "-z"]), &line).unwrap();
    let mut record = store.read();
    record.turns[0].tree = String::from_utf8(tree).unwrap().trim().to_owned();
    store.write(&record).unwrap();
    let (_, kept) = s.plan("s");
    assert_eq!(kept, why("n\u{fffd}", "its name is not text"));
}

#[test]
fn a_file_that_is_not_there_as_git_says_is_left() {
    let s = setup();
    s.write("a", "1");
    let disk = Disk::open(&s.root).unwrap();
    assert!(matches!(disk.look("a").unwrap(), Look::There(_)));
    s.take("s");
    s.snapshots
        .holding(
            Place {
                dir: &s.root,
                id: &id(&s.root),
            },
            |held| {
                let want = |path: &str, now| Want {
                    path: path.into(),
                    now,
                    goal: None,
                };
                let mut kept = Vec::new();
                let wants = vec![want("a", Some(true)), want("gone", Some(false))];
                assert!(held.steps(wants, &mut kept)?.is_empty());
                let why: Vec<&str> = kept.iter().map(|k| k.why.as_str()).collect();
                assert_eq!(why, ["it is not in the folder as git says"; 2]);
                Ok(())
            },
        )
        .unwrap();
}

#[test]
fn names_that_differ_only_in_case_do_not_overwrite_each_other() {
    let s = setup();
    s.write("Name", "1");
    s.write("same", "1");
    s.take("s");
    let insensitive = s.root.join("NAME").exists();
    // The disk itself is asked, not git's configuration.
    let said = if insensitive { "false" } else { "true" };
    run(&s.root, &["config", "core.ignorecase", said]);
    // The turn has both `same` and `SAME`: only one fits.
    let store = s.store();
    let tree = store.read().turns[0].tree.clone();
    let ls = args(&["ls-tree", "-z", &tree]);
    let mut entries = store.git(&ls, &[]).unwrap();
    let twin = String::from_utf8(entries.clone()).unwrap();
    let twin = twin
        .split('\0')
        .find(|e| e.ends_with("same"))
        .unwrap()
        .replace("same", "SAME");
    entries.extend([twin.as_bytes(), b"\0"].concat());
    let tree = store.git(&args(&["mktree", "-z"]), &entries).unwrap();
    let mut record = store.read();
    record.turns[0].tree = String::from_utf8(tree).unwrap().trim().to_owned();
    store.write(&record).unwrap();
    s.remove("same");
    let (list, kept) = s.plan("s");
    let twice = "another file's name differs from its own only in case";
    let both = named(&[("SAME", BringBack), ("same", BringBack)]);
    let left = [why("SAME", twice), why("same", twice)].concat();
    let expected = if insensitive {
        (vec![], left)
    } else {
        (both, vec![])
    };
    assert_eq!((list, kept), expected);
    s.write("same", "1");
    // A file whose name changed case: its new name goes and its old one comes back, though on a
    // file system that ignores case they are one file.
    std::fs::rename(s.root.join("Name"), s.root.join("name")).unwrap();
    let going = |held: &Held| {
        let want = |path: &str, now: Option<bool>, goal| Want {
            path: path.into(),
            now,
            goal,
        };
        let back = Goal::Blob {
            oid: "0".repeat(40),
            exec: false,
            link: false,
        };
        let mut kept = Vec::new();
        let back = want("Name", None, Some(back));
        let steps = held.steps(
            vec![want("name", Some(false), None), back.clone()],
            &mut kept,
        )?;
        let paths: Vec<String> = steps.into_iter().map(|step| step.path).collect();
        assert_eq!(
            (paths, kept.len()),
            (vec!["name".to_owned(), "Name".into()], 0)
        );
        assert_eq!(held.one(".git", ".GIT"), insensitive);
        // The new name staying, it is another file in the way there.
        let alone = held.steps(vec![back], &mut kept)?;
        assert_eq!(alone.is_empty(), insensitive);
        let why: Vec<&str> = kept.iter().map(|k| k.why.as_str()).collect();
        let taken = ["a file git does not follow is in its place"];
        assert_eq!(why, if insensitive { &taken[..] } else { &[] });
        Ok(())
    };
    let (id, dir) = s.at();
    s.snapshots
        .holding(Place { dir: &dir, id: &id }, going)
        .unwrap();
}

#[test]
fn too_many_files_or_bytes_are_refused_whole() {
    let s = setup();
    s.take("s");
    for n in 0..=FILES_LIMIT {
        s.write(&format!("many/{n}"), "");
    }
    let refused = s.try_plan(&turn("s"), None).unwrap_err().to_string();
    let many = FILES_LIMIT + 1;
    let expected =
        format!("{many} files differ, too many to restore at once: restore them one by one");
    assert_eq!(refused, expected);
    let one = s.try_plan(&turn("s"), Some("many/7")).unwrap();
    assert_eq!(listed(&one).0, named(&[("many/7", Delete)]));
    s.remove("many/0");
    assert_eq!(s.plan("s").0.len(), FILES_LIMIT);
    std::fs::remove_dir_all(s.root.join("many")).unwrap();
    // Sparse files, each one small enough.
    for n in 0..6 {
        s.write(&format!("big{n}"), "");
        let file = std::fs::File::create(s.root.join(format!("big{n}"))).unwrap();
        file.set_len(FILE_LIMIT).unwrap();
    }
    let from = turn("s");
    let token = s.try_plan(&from, None).unwrap().token;
    let refused = s.run((&from, None), &token, &nobody).unwrap_err();
    let large = "These files are too large together to restore at once: restore them one by one";
    assert_eq!((refused.message.as_str(), refused.save), (large, None));
    assert!(!s.gone("big0"));
}

/// The coordinator's second trap: a restore's safety copy is no turn.
#[test]
fn safety_copies_have_their_own_bounds_and_push_no_turn_out() {
    let s = setup();
    s.write("a", "1");
    for _ in 0..super::super::KEEP {
        s.take("s");
    }
    let (id, dir) = s.at();
    let at = Place { dir: &dir, id: &id };
    let kept = s.snapshots.history(&dir, &id).unwrap();
    assert_eq!(kept.len(), super::super::KEEP);
    s.write("a", "2");
    let mut last = s.restore(&turn("s"), None).save;
    for _ in 0..saves::KEEP {
        last = s.undo(last).unwrap().save;
    }
    assert_eq!(s.snapshots.history(&dir, &id).unwrap().len(), kept.len());
    assert_eq!(s.saves().len(), saves::KEEP);
    assert_eq!(s.saves()[0].id, last);
    assert_eq!(mode(&s.saves_dir()), 0o700);
    // Past their size, or their age, they go: the last one never for its size.
    saves::trim(&s.saves_dir(), NOW, 0);
    assert_eq!(s.saves().len(), 1);
    // An empty folder, a restore that never began.
    let (_, empty) = saves::create(&s.saves_dir(), &id, 1).unwrap();
    assert_eq!(mode(&empty), 0o700);
    s.snapshots.sweep(last + AGE_MS);
    assert!(!empty.exists());
    assert_eq!(s.snapshots.saves(at).unwrap().len(), 1);
    s.snapshots.sweep(last + AGE_MS + 1);
    assert_eq!(s.snapshots.saves(at).unwrap(), vec![]);
    assert!(!s.saves_dir().exists());
}

#[test]
fn what_restores_replaced_follows_its_worktree() {
    let s = setup();
    s.write("a", "1");
    s.take("s");
    s.write("a", "2");
    s.restore(&turn("s"), None);
    let (id, dir) = s.at();
    let to = format!("{id}-moved");
    let kept = |id: &str| {
        let at = Place { dir: &dir, id };
        let turns = s.snapshots.history(&dir, id).unwrap().len();
        (turns, s.snapshots.saves(at).unwrap().len())
    };
    s.snapshots.rename(&id, &to);
    assert_eq!((kept(&id), kept(&to)), ((0, 0), (1, 1)));
    // Renamed again with nothing kept there.
    s.snapshots.rename(&id, "/nowhere");
    s.snapshots.rename(&to, &id);
    // A store whose list cannot be read keeps them, and so does the next turn.
    std::fs::write(s.store().record(), "{").unwrap();
    s.snapshots.sweep(NOW);
    assert_eq!(kept(&id), (0, 1));
    s.take("s");
    assert_eq!(kept(&id), (1, 1));
    // Of a worktree that is not there (its drive is not mounted, say), what restores replaced
    // stays; the turns go, as before.
    s.snapshots.rename(&id, &to);
    s.snapshots.sweep(NOW);
    assert_eq!(kept(&to), (0, 1));
    s.snapshots.forget(std::slice::from_ref(&to));
    assert_eq!(kept(&to), (0, 0));
    s.take("s");
    s.write("a", "3");
    s.restore(&turn("s"), None);
    s.snapshots.forget(std::slice::from_ref(&id));
    assert_eq!(kept(&id), (0, 0));
    assert!(!s.store().dir.exists());
}

#[test]
fn a_file_swapped_after_it_was_looked_at_is_not_touched() {
    let s = setup();
    s.write("d/a", "1");
    let disk = Disk::open(&s.root).unwrap();
    let Look::There(seen) = disk.look("d/a").unwrap() else {
        panic!("it is there");
    };
    let saved = s.tmp.path().join("saved");
    std::fs::write(&saved, "new").unwrap();
    let file = Kept {
        perm: 0o644,
        link: false,
    };
    let link = Kept {
        perm: 0,
        link: true,
    };
    let copy = s.tmp.path().join("copy");
    disk.still("d/a", &seen).unwrap();
    // Changed, or gone, once it was copied.
    let mut other = seen.clone();
    other.size = 9;
    assert!(disk.still("d/a", &other).is_err());
    assert!(disk.still("d/b", &seen).is_err());
    // Nothing is written over a file that is there, nor left beside it.
    assert!(disk.put("d/a", None, (&file, &saved), 1).is_err());
    assert!(disk.put("d/a", None, (&link, &saved), 1).is_err());
    s.write("d/a", "22");
    let changed = |done: io::Result<()>| {
        assert_eq!(done.unwrap_err().to_string(), "it changed meanwhile");
    };
    changed(disk.put("d/a", Some(&seen), (&file, &saved), 1));
    changed(disk.put("d/a", Some(&seen), (&link, &saved), 1));
    changed(disk.remove("d/a", &seen, 1));
    changed(disk.copy("d/a", &seen, &copy));
    s.remove("d/a");
    changed(disk.put("d/a", Some(&seen), (&file, &saved), 1));
    changed(disk.remove("d/a", &seen, 1));
    std::fs::remove_dir(s.root.join("d")).unwrap();
    changed(disk.put("d/a", Some(&seen), (&file, &saved), 1));
    changed(disk.copy("d/a", &seen, &copy));
    // Its folder is a link now.
    symlink(s.tmp.path(), s.root.join("d")).unwrap();
    let refused = disk.put("d/a", None, (&file, &saved), 1).unwrap_err();
    assert_eq!(refused.to_string(), "d is in the way");
    assert_eq!(disk.look("d/a").unwrap(), Look::Blocked("d".into()));
    // Names git never gives.
    for name in [
        "../saved",
        "a/../../saved",
        ".git/config",
        "a/.GIT/x",
        "",
        "a//b",
    ] {
        assert!(disk.look(name).is_err(), "{name}");
    }
    let names = std::fs::read_dir(&s.root).unwrap();
    assert!(
        names
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().contains("hive"))
    );
    // A pipe is not a file to read, and never waited on.
    let pipe = s.root.join("pipe");
    nix::unistd::mkfifo(&pipe, nix::sys::stat::Mode::S_IRWXU).unwrap();
    let Look::There(seen) = disk.look("pipe").unwrap() else {
        panic!("it is there");
    };
    assert_eq!(seen.kind, Kind::Other);
    assert!(!disk.holds("pipe", &seen, &file, &saved).unwrap());
    assert_eq!(
        seen.id[1],
        i128::from(std::fs::symlink_metadata(&pipe).unwrap().ino())
    );
}

#[test]
fn what_the_disk_refuses_is_an_error_and_a_copy_that_cannot_go_stays() {
    let s = setup();
    s.write("shut/a", "1");
    s.write("read/a", "1");
    let disk = Disk::open(&s.root).unwrap();
    let saved = s.tmp.path().join("saved");
    std::fs::write(&saved, "new").unwrap();
    let file = Kept {
        perm: 0o644,
        link: false,
    };
    let error = |err: io::Error| err.raw_os_error();
    let denied = Some(nix::errno::Errno::EACCES as i32);
    // Neither "nothing there" nor "in the way": it cannot tell.
    chmod(&s.root.join("shut"), 0o000);
    assert_eq!(disk.look("shut/a").map_err(error), Err(denied));
    chmod(&s.root.join("shut"), 0o700);
    let long = "n".repeat(300);
    let too_long = Some(nix::errno::Errno::ENAMETOOLONG as i32);
    assert_eq!(disk.look(&long).map_err(error), Err(too_long));
    // A folder it may not make.
    let read = s.root.join("read");
    chmod(&read, 0o500);
    let put = disk.put("read/new/a", None, (&file, &saved), 1);
    assert_eq!(put.map_err(error), Err(denied));
    let kept = read.join("save");
    chmod(&read, 0o700);
    std::fs::create_dir(&kept).unwrap();
    chmod(&read, 0o500);
    saves::drop_dir(&kept);
    assert!(kept.exists());
    chmod(&read, 0o700);
    saves::drop_dir(&kept);
    assert!(!kept.exists());
}

#[test]
fn a_new_file_gets_the_umasks_permissions_and_a_program_who_reads_it_may_run_it() {
    assert_eq!(with_exec(0o777, false), 0o666);
    assert_eq!(with_exec(0o640, true), 0o750);
    assert_eq!(with_exec(0o755, false), 0o644);
    let s = setup();
    s.write("run", "r");
    chmod(&s.root.join("run"), 0o700);
    s.write("plain", "p");
    let (run, plain) = (mode(&s.root.join("run")), mode(&s.root.join("plain")));
    s.take("s");
    s.remove("run");
    s.remove("plain");
    s.restore(&turn("s"), None);
    assert_eq!(run, 0o700);
    assert_eq!(mode(&s.root.join("plain")), plain);
    assert_eq!(mode(&s.root.join("run")), plain | (plain & 0o444) >> 2);
}

#[test]
fn a_linked_worktree_is_restored_alone() {
    let s = setup();
    s.write("a", "1");
    let linked = s.tmp.path().join("linked");
    let path = linked.to_str().unwrap();
    run(&s.root, &["worktree", "add", "-q", "-b", "other", path]);
    std::fs::write(linked.join("f"), "1").unwrap();
    take(&s.snapshots, &linked, "s", 1000);
    std::fs::write(linked.join("f"), "2").unwrap();
    // The turn is that worktree's: not the main one's.
    assert!(s.try_plan(&turn("s"), None).is_err());
    let name = id(&linked);
    let at = Place {
        dir: &linked,
        id: &name,
    };
    let token = s.snapshots.plan(at, &turn("s"), None).unwrap().token;
    let what = (&turn("s"), None);
    let restored = s.snapshots.restore(at, what, &token, NOW, &nobody).unwrap();
    assert_eq!(restored, done(1, NOW));
    assert_eq!(std::fs::read(linked.join("f")).unwrap(), b"1");
}

#[test]
fn a_new_file_takes_its_name_only_where_nothing_is_with_hard_links_or_without() {
    use super::super::disk::{claim, placed_new, put_new};
    use nix::errno::Errno;
    let tmp = tempfile::tempdir().unwrap();
    let path = |name: &str| tmp.path().join(name);
    let folder = std::fs::File::open(tmp.path()).unwrap().into();
    std::fs::write(path("temp"), "new").unwrap();
    std::fs::write(path("there"), "theirs").unwrap();
    // Nothing is written over, nor taken away.
    for put in [put_new, claim] {
        let refused = put(&folder, "temp", "there").unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(path("there")).unwrap(), b"theirs");
        put(&folder, "temp", "name").unwrap();
        assert_eq!(std::fs::read(path("name")).unwrap(), b"new");
        assert!(!path("temp").exists());
        std::fs::rename(path("name"), path("temp")).unwrap();
        // Without what it was to put there, the name is free again.
        assert!(put(&folder, "gone", "other").is_err());
        assert!(!path("other").exists());
    }
    // A folder has no hard links: it is renamed.
    std::fs::create_dir_all(path("folder/in")).unwrap();
    assert!(put_new(&folder, "folder", "there").is_err());
    put_new(&folder, "folder", "elsewhere").unwrap();
    assert!(path("elsewhere/in").exists() && !path("folder").exists());
    // Only a disk without hard links needs a rename, and only one without either needs a claim.
    let asked = |linked, renamed| {
        let (mut rename, mut claim) = (false, false);
        let placed = placed_new(
            linked,
            || {
                rename = true;
                renamed
            },
            || {
                claim = true;
                Ok(())
            },
        );
        (placed.is_ok(), rename, claim)
    };
    let (taken, cannot) = (Err(Errno::EEXIST), Err(Errno::ENOTSUP));
    assert_eq!(asked(Ok(()), cannot), (true, false, false));
    assert_eq!(asked(taken, Ok(())), (false, false, false));
    assert_eq!(asked(cannot, Ok(())), (true, true, false));
    assert_eq!(asked(cannot, taken), (false, true, false));
    assert_eq!(asked(cannot, cannot), (true, true, true));
}

/// What a program writes between the last look at a file and the moment it is replaced or deleted
/// is still there after.
#[test]
fn what_is_written_in_between_is_neither_replaced_nor_deleted() {
    use super::super::disk::{SWAP, cleaned, is_left, left, renamed, swapped, take_out};
    use nix::errno::Errno;
    let s = setup();
    let disk = Disk::open(&s.root).unwrap();
    let folder = std::fs::File::open(&s.root).unwrap().into();
    let swap = || renamed(&folder, "temp", "a", SWAP);
    let look = |path: &str| match disk.look(path).unwrap() {
        Look::There(seen) => seen,
        _ => panic!("{path} is there"),
    };
    let message = |done: io::Result<()>| done.unwrap_err().to_string();
    let start = || {
        for (path, text) in [("a", "old"), ("temp", "new")] {
            let _ = std::fs::remove_file(s.root.join(path));
            s.write(path, text);
        }
        look("a")
    };
    let changed = "it changed meanwhile";
    let place = |seen: &Seen, swap: nix::Result<()>, back: &dyn Fn() -> nix::Result<()>| {
        swapped(&folder, ("temp", "a"), seen, swap, back)
    };

    // Nothing in between.
    let seen = start();
    place(&seen, swap(), &swap).unwrap();
    assert_eq!((s.read("a"), s.gone("temp")), (b"new".to_vec(), true));
    let seen = start();
    s.remove("temp");
    take_out(&folder, "a", "temp", &seen).unwrap();
    assert!(s.gone("a") && s.gone("temp"));

    // Another program writes, through the file or in its place, even as many bytes; makes it a
    // program, a link or a folder; or renames another over it.
    let writes: [&dyn Fn(); 6] = [
        &|| s.write("a", "mine"),
        &|| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            s.write("a", "own");
        },
        &|| {
            s.write("other", "old");
            std::fs::rename(s.root.join("other"), s.root.join("a")).unwrap();
        },
        &|| chmod(&s.root.join("a"), 0o755),
        &|| {
            s.remove("a");
            symlink("old", s.root.join("a")).unwrap();
        },
        &|| {
            s.remove("a");
            std::fs::create_dir(s.root.join("a")).unwrap();
        },
    ];
    for (i, write) in writes.iter().enumerate() {
        let seen = start();
        write();
        let theirs = look("a");
        assert_eq!(message(place(&seen, swap(), &swap)), changed, "{i}");
        assert!(
            look("a").id == theirs.id && look("a").perm == theirs.perm,
            "{i}"
        );
        assert_eq!(s.read("temp"), b"new", "{i}");
        s.remove("temp");
        assert_eq!(
            message(take_out(&folder, "a", "temp", &seen)),
            changed,
            "{i}"
        );
        assert!(
            look("a").id == theirs.id && look("a").perm == theirs.perm,
            "{i}"
        );
        assert!(s.gone("temp"), "{i}");
        let _ = std::fs::remove_dir(s.root.join("a"));
    }

    // Deleted in between, it stays so.
    let seen = start();
    s.remove("a");
    assert_eq!(message(place(&seen, swap(), &swap)), changed);
    assert_eq!(message(take_out(&folder, "a", "gone", &seen)), changed);
    assert!(s.gone("a"));
    // A disk that swaps nothing renames.
    let seen = start();
    place(&seen, Err(Errno::ENOTSUP), &swap).unwrap();
    assert_eq!((s.read("a"), s.gone("temp")), (b"new".to_vec(), true));
    // It could not go back: it says where it is.
    let seen = start();
    s.write("a", "mine");
    let stuck = place(&seen, swap(), &|| Err(Errno::EIO));
    assert_eq!(message(stuck), left("temp").to_string());
    assert_eq!(
        (s.read("temp"), s.read("a")),
        (b"mine".to_vec(), b"new".to_vec())
    );
    // Nor from there when its place is taken again: here by the file itself, which a service
    // killed as it put it there left with both names, so that moving it aside does nothing.
    let seen = start();
    s.write("a", "mine");
    s.remove("temp");
    std::fs::hard_link(s.root.join("a"), s.root.join("temp")).unwrap();
    let stuck = take_out(&folder, "a", "temp", &seen).unwrap_err();
    assert!(is_left(&stuck));
    assert_eq!(stuck.to_string(), left("temp").to_string());
    assert_eq!(
        (s.read("temp"), s.read("a")),
        (b"mine".to_vec(), b"mine".to_vec())
    );
    assert_eq!(
        left("temp").to_string(),
        "it changed meanwhile, and is now beside it as temp"
    );
    // Written into while it was in place, what Hive made is no longer only its own.
    let place_back = |write: &str, placed: io::Result<()>| {
        start();
        let made = look("temp");
        if !write.is_empty() {
            s.write("temp", write);
        }
        cleaned(&folder, "temp", &made, placed)
    };
    let failed = || Err(io::Error::other(changed));
    assert_eq!(message(place_back("", failed())), changed);
    assert!(s.gone("temp"));
    place_back("", Ok(())).unwrap();
    assert!(s.gone("temp"));
    let beside = "it changed meanwhile; another change to it is beside it as temp";
    assert_eq!(message(place_back("theirs", failed())), beside);
    assert_eq!(s.read("temp"), b"theirs");
    let told = place_back("theirs", Err(left("temp"))).unwrap_err();
    assert!(is_left(&told) && !is_left(&io::Error::other(changed)));
    assert_eq!(s.read("temp"), b"theirs");
    let seen = start();
    place(&seen, swap(), &swap).unwrap();
    // What the disk refuses is said as it is, and nothing is left beside the file.
    let long = "n".repeat(300);
    let refused = take_out(&folder, &long, "gone", &seen).unwrap_err();
    assert_eq!(refused.raw_os_error(), Some(Errno::ENAMETOOLONG as i32));
    let file = Kept {
        perm: 0o644,
        link: false,
    };
    let nowhere = s.root.join("nowhere");
    assert!(
        disk.put("a", Some(&look("a")), (&file, &nowhere), 5)
            .is_err()
    );
    assert_eq!(
        (s.read("a"), s.gone(".hive-restore-5.tmp")),
        (b"new".to_vec(), true)
    );
    assert!(renamed(&folder, "a", "no\0", SWAP).is_err());
    assert!(renamed(&folder, "no\0", "a", SWAP).is_err());
}

/// An access control list is no extended attribute on macOS: a file written over keeps it.
#[cfg(target_os = "macos")]
#[test]
fn a_file_written_over_keeps_its_access_control_list() {
    let s = setup();
    s.write("a", "1");
    s.take("s");
    s.write("a", "2");
    let path = s.root.join("a");
    let entry = "everyone allow readattr";
    let mut acl = std::process::Command::new("/bin/chmod");
    assert!(
        acl.args(["+a", entry])
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    s.restore(&turn("s"), None);
    assert_eq!(s.read("a"), b"1");
    let listed = std::process::Command::new("/bin/ls")
        .arg("-le")
        .arg(&path)
        .output();
    let listed = String::from_utf8(listed.unwrap().stdout).unwrap();
    assert!(listed.contains(entry), "{listed}");
}

#[test]
fn a_restore_of_nothing_saves_nothing() {
    let s = setup();
    s.write("a", "1");
    s.take("s");
    let token = s.try_plan(&turn("s"), None).unwrap().token;
    let failed = s.run((&turn("s"), None), &token, &nobody).unwrap_err();
    assert_eq!(failed.message, "There is nothing to restore");
    assert_eq!((failed.save, s.saves()), (None, vec![]));
}

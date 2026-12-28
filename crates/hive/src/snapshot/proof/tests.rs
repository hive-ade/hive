use std::os::unix::fs::{PermissionsExt, symlink};
use std::time::SystemTime;

use super::super::tests::{id, repo, take};
use super::*;
use crate::health::tests::{commit, run};

/// A worktree and its store, whose proofs are of the tree `git add -A` makes now.
struct Setup {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    snapshots: Snapshots,
}

fn setup() -> Setup {
    let (tmp, root, snapshots) = repo();
    Setup {
        _tmp: tmp,
        root,
        snapshots,
    }
}

impl Setup {
    fn write(&self, path: &str, text: &str) {
        let path = self.root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn store(&self) -> Store {
        self.snapshots.store(&Repo::of(&self.root).unwrap()).0
    }

    /// A turn now, and what it proves.
    fn proof(&self) -> (Turn, Proof) {
        let turn = take(&self.snapshots, &self.root, "s", 1);
        let proof = self.store().proof(turn.proof.as_deref()).unwrap();
        (turn, proof)
    }

    fn chmod(&self, path: &str, mode: u32) {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(self.root.join(path), mode).unwrap();
    }
}

/// The files of `tree` that would be read again.
fn unread(s: &Setup, tree: &str) -> Vec<String> {
    let (store, id) = (s.store(), id(&s.root));
    store.load(&s.root, &id, tree).unwrap();
    let git = store.as_hives(&s.root, &id, tree).unwrap();
    let out = store.run(git, &args(&["diff-files", "--name-only"]), &[]);
    let out = String::from_utf8(out.unwrap()).unwrap();
    out.lines().map(str::to_owned).collect()
}

fn sorted(proof: &Proof) -> Vec<String> {
    let names = proof.inexact.keys();
    let mut names: Vec<_> = names.map(|n| String::from_utf8_lossy(n).into()).collect();
    names.sort();
    names
}

fn unseen(proof: &Proof) -> Vec<&str> {
    let mut names: Vec<&str> = proof.unseen.iter().map(String::as_str).collect();
    names.sort_unstable();
    names
}

#[test]
fn a_file_is_exact_only_when_its_blob_is_its_bytes() {
    let s = setup();
    s.write(".gitattributes", "*.t text\n*.f filter=x\n");
    s.write("dos.t", "a\r\n");
    s.write("unix.t", "a\n");
    s.write("raw", "a\r\n");
    s.write("run", "r");
    s.chmod("run", 0o755);
    symlink("raw", s.root.join("link")).unwrap();
    // Stored through a filter that keeps the length, then taken for unchanged by git, though the
    // filter and the attribute are gone.
    s.write("secret.f", "SECRET");
    let old = SystemTime::now() - Duration::from_secs(100);
    let file = std::fs::File::options();
    let touch = |path: &str| {
        let file = file.clone().write(true).open(s.root.join(path)).unwrap();
        file.set_modified(old).unwrap();
    };
    touch("secret.f");
    let clean = ["config", "filter.x.clean", "sed s/SECRET/XXXXXX/"];
    run(&s.root, &clean);
    // Told not to be looked at, and changed since: one as long, one not.
    for path in ["skipped", "assumed"] {
        s.write(path, "1");
    }
    commit(&s.root, "c");
    run(&s.root, &["add", "-A"]);
    run(&s.root, &["update-index", "--skip-worktree", "skipped"]);
    run(&s.root, &["update-index", "--assume-unchanged", "assumed"]);
    s.write("skipped", "2");
    s.write("assumed", "22");
    run(&s.root, &["config", "--unset", "filter.x.clean"]);
    s.write(".gitattributes", "*.t text\n");
    let (turn, proof) = s.proof();
    let inexact = ["assumed", "dos.t", "secret.f", "skipped"];
    assert_eq!(sorted(&proof), inexact);
    for name in [&b"unix.t"[..], b"raw", b"run", b"link", b".gitattributes"] {
        assert!(proof.exact(name) && !proof.inexact(name));
    }
    assert!(!proof.exact(b"dos.t") && proof.inexact(b"dos.t"));
    // Untouched, it is as it was; else it may be anything.
    let touched = |name: &[u8]| proof.touched(&s.root, name);
    assert!(inexact.iter().all(|name| !touched(name.as_bytes())));
    assert!(!touched(b"raw"));
    s.write("dos.t", "a\r\n");
    assert!(touched(b"dos.t"));
    std::fs::remove_file(s.root.join("secret.f")).unwrap();
    assert!(touched(b"secret.f"));
    // As the turn's own files are: gone, or no longer a program, is not exact.
    std::fs::remove_file(s.root.join("raw")).unwrap();
    s.chmod("run", 0o644);
    let store = s.store();
    let mut names = store.inexact(&s.root, &id(&s.root), &turn.tree).unwrap();
    names.sort();
    let all = ["assumed", "dos.t", "raw", "run", "secret.f", "skipped"];
    assert_eq!(names, all.map(|name| name.as_bytes().to_vec()));
}

#[test]
fn what_was_compared_once_is_not_read_again_and_a_broken_index_is_made_again() {
    let s = setup();
    s.write("a", "1");
    let (turn, proof) = s.proof();
    assert_eq!(sorted(&proof), [""; 0]);
    let store = s.store();
    let index = store.exact(&id(&s.root));
    assert_eq!(unread(&s, &turn.tree), [""; 0]);
    let again = store.inexact(&s.root, &id(&s.root), &turn.tree).unwrap();
    assert_eq!(again, Vec::<Vec<u8>>::new());
    assert_eq!(unread(&s, &turn.tree), [""; 0]);
    // It lasts through a prune, which drops the snapshot's own, until no turn is of its worktree.
    store.prune().unwrap();
    assert!(index.exists() && !store.index(&id(&s.root)).exists());
    std::fs::write(index.with_extension("exact.lock"), "").unwrap();
    std::fs::write(&index, "not an index").unwrap();
    // The turn is a diff's base all the same; it proves nothing.
    let (turn, proof) = s.proof();
    assert_eq!((turn.proof, proof), (None, Proof::default()));
    assert!(!index.exists() && !index.with_extension("exact.lock").exists());
    assert!(s.proof().0.proof.is_some());
    assert!(index.exists());
    s.snapshots.rename(&id(&s.root), "/elsewhere");
    store.prune().unwrap();
    assert!(!index.exists());
}

#[test]
fn all_that_was_there_and_not_in_the_tree_is_noted() {
    let s = setup();
    s.write("ignored/deep/x", "x");
    s.write("src/a", "a");
    s.write("src/x.log", "x");
    s.write(".git/info/exclude", "Mine\n");
    s.write("Mine", "m");
    // It ignores itself, as the folders of a virtual environment or a cache do.
    s.write("venv/.gitignore", "*\n");
    s.write("venv/bin/python", "p");
    std::fs::create_dir_all(s.root.join("empty/in")).unwrap();
    let (_, proof) = s.proof();
    let noted = ["ignored", "mine", "src/x.log", "venv"];
    assert_eq!(unseen(&proof), noted);
    let absent = |proof: &Proof, name: &str| proof.absent(name, &HashSet::new());
    let there = [
        "ignored",
        "ignored/deep/y",
        "IGNORED/x",
        "mine",
        "src/x.log",
        "src/X.log/in",
        "venv/new",
    ];
    for name in there {
        assert!(!absent(&proof, name), "{name}");
    }
    for name in ["new", "src/new", "empty/in/new", "ignored2", "min", "x.log"] {
        assert!(absent(&proof, name), "{name}");
    }
    // Under a repository of the tree, which tells none of its files.
    let nested = HashSet::from(["src/sub".to_owned()]);
    assert!(!proof.absent("src/Sub/f", &nested) && !proof.absent("src/sub", &nested));
    assert!(proof.absent("src/sub2", &nested));
    // Nothing noted proves nothing.
    let none = Proof::default();
    assert!(!absent(&none, "new") && !none.exact(b"new") && !none.touched(&s.root, b"new"));
}

#[test]
fn a_folder_that_cannot_be_read_is_noted_or_anything_may_have_been_there() {
    let s = setup();
    s.write("shut/x", "x");
    s.write("dir/shut/x", "x");
    s.write("dir/a", "a");
    s.write("ignored/x", "x");
    std::fs::create_dir(s.root.join("empty")).unwrap();
    for path in ["shut", "dir/shut"] {
        s.chmod(path, 0o000);
    }
    let (_, proof) = s.proof();
    // The empty one too: git is not asked to look into any of them.
    assert_eq!(unseen(&proof), ["dir/shut", "empty", "ignored", "shut"]);
    assert!(proof.absent("dir/new", &HashSet::new()));
    // Files of the tree's in it: git had to look, and could not.
    for path in ["shut", "dir/shut"] {
        s.chmod(path, 0o700);
    }
    s.proof();
    s.chmod("shut", 0o000);
    let (_, proof) = s.proof();
    s.chmod("shut", 0o700);
    assert_eq!(unseen(&proof), [""]);
    assert!(!proof.absent("dir/new", &HashSet::new()));
    // It could not compare them either.
    assert!(!proof.exact(b"shut/x") && proof.exact(b"dir/a"));
}

#[test]
fn a_repository_of_sha256_ids_is_proven_too() {
    let s = setup();
    let root = s.root.with_file_name("sha256");
    std::fs::create_dir(&root).unwrap();
    run(&root, &["init", "-q", "--object-format=sha256"]);
    std::fs::write(root.join(".gitattributes"), "* text\n").unwrap();
    std::fs::write(root.join("dos"), "a\r\n").unwrap();
    let turn = take(&s.snapshots, &root, "s", 1);
    let store = s.snapshots.store(&Repo::of(&root).unwrap()).0;
    let proof = store.proof(turn.proof.as_deref()).unwrap();
    assert_eq!((turn.tree.len(), sorted(&proof)), (64, vec!["dos".into()]));
}

#[test]
fn a_proof_reads_as_it_was_written_and_a_damaged_one_does_not_panic() {
    let proof = Proof::parse(b"w1.2 a b\0dDir/\0d\0\0w\0wx");
    assert_eq!(proof.inexact[&b"a b"[..]], "1.2");
    assert_eq!(unseen(&proof), ["", "dir"]);
    assert_eq!(sorted(&proof), ["", "a b"]);
    let s = setup();
    let (turn, _) = s.proof();
    let missing = "0".repeat(40);
    assert!(s.store().proof(Some(&missing)).is_err());
    let sizes = [turn.proof.unwrap(), missing.clone()];
    let sizes = s.store().sizes(sizes.into_iter()).unwrap();
    // One git does not have is left out.
    assert_eq!((sizes.len(), sizes.contains_key(&missing)), (1, false));
}

#[test]
fn a_folder_of_files_git_converts_is_no_folder_the_turn_has_nothing_in() {
    let s = setup();
    s.write(".gitattributes", "*.txt text\n");
    s.write("assets/a.txt", "a\r\n");
    s.write("assets/deep/b.txt", "b\r\n");
    let (_, proof) = s.proof();
    assert_eq!(sorted(&proof), ["assets/a.txt", "assets/deep/b.txt"]);
    assert_eq!(unseen(&proof), [""; 0]);
    assert!(proof.absent("assets/new", &HashSet::new()));
}

#[test]
fn what_a_stopped_comparison_had_read_stays_known() {
    let s = setup();
    for path in ["a", "b", "c"] {
        s.write(path, "1");
    }
    let turn = take(&s.snapshots, &s.root, "s", 1);
    let (store, id) = (s.store(), id(&s.root));
    std::fs::remove_file(store.exact(&id)).unwrap();
    // A byte at a time, all of them are read all the same.
    store.load(&s.root, &id, &turn.tree).unwrap();
    let found = store.compared(&s.root, &id, &turn.tree, 1).unwrap();
    assert_eq!((found.len(), unread(&s, &turn.tree).len()), (0, 0));
    // Git stopped in the middle leaves its lock: gone, and no file is read again but the new.
    s.write("c", "2");
    let tree = take(&s.snapshots, &s.root, "s", 2).tree;
    s.write("c", "3");
    let lock = store.exact(&id).with_extension("exact.lock");
    std::fs::write(&lock, "").unwrap();
    assert!(store.compared(&s.root, &id, &tree, 1).is_err());
    assert!(!lock.exists());
    assert_eq!(unread(&s, &tree), ["c"]);
}

/// What is read is in the index: a large file of Git LFS's would be read at every turn.
#[test]
fn a_file_of_another_size_than_its_blob_is_told_without_reading_it() {
    let s = setup();
    s.write(".gitattributes", "*.t text\n");
    s.write("dos.t", "a\r\n");
    s.write("unix.t", "a\n");
    let (turn, proof) = s.proof();
    assert_eq!(sorted(&proof), ["dos.t"]);
    let (store, id) = (s.store(), id(&s.root));
    let git = store.as_hives(&s.root, &id, &turn.tree).unwrap();
    let read = store.run(git, &args(&["ls-files"]), &[]).unwrap();
    let read = String::from_utf8(read).unwrap();
    let read: Vec<_> = read.lines().collect();
    assert_eq!(read, [".gitattributes", ".gitignore", "a", "unix.t"]);
}

#[test]
fn files_are_read_so_many_bytes_at_a_time() {
    let files = |sizes: &[u64]| -> Vec<(Vec<u8>, u64)> {
        let line = |(i, &size): (usize, &u64)| (vec![b'a' + i as u8], size);
        sizes.iter().enumerate().map(line).collect()
    };
    let cut_at = |sizes: &[u64], most: u64| -> Vec<String> {
        let batches = batches(files(sizes), most);
        let text = |batch| String::from_utf8(batch).unwrap();
        batches.into_iter().map(text).collect()
    };
    let cut = |sizes: &[u64]| cut_at(sizes, 10);
    assert_eq!(cut(&[]), [""; 0]);
    assert_eq!(cut(&[4, 5, 1, 1]), ["abc", "d"]);
    // One larger than a batch goes alone, or ends one.
    assert_eq!(cut(&[20, 0, 0, 9, 30, 1]), ["a", "bcde", "f"]);
    // A turn's: small files share one git call, and 1 GiB ends it.
    let mib = 1 << 20;
    assert_eq!(cut_at(&[1, 4096, mib, 9], BATCH), ["abcd"]);
    assert_eq!(cut_at(&[1023 * mib, mib - 1, 1, 9], BATCH), ["abc", "d"]);
}

#[test]
fn a_git_that_is_too_old_is_said_in_plain_words() {
    let old = "git read-tree failed: unknown option: --attr-source=4b\nusage: git [-v]";
    let said = |text: &str| plainly(io::Error::other(text)).to_string();
    assert_eq!(said(old), "Restoring needs git 2.41 or later");
    assert_eq!(said("git read-tree failed: no"), "git read-tree failed: no");
}

#[test]
fn a_turn_dropped_while_its_files_were_compared_leaves_nothing() {
    let s = setup();
    let (turn, _) = s.proof();
    let store = s.store();
    let refs = || {
        let out = store.git(&args(&["for-each-ref", "--format=%(refname)"]), &[]);
        String::from_utf8(out.unwrap()).unwrap()
    };
    let there = refs();
    assert!(there.contains("refs/proofs/s/1"));
    let other = Turn {
        n: 7,
        ..turn.clone()
    };
    assert_eq!(store.note(&other, b"").unwrap(), None);
    assert_eq!(refs(), there);
    let noted = store.note(&turn, b"dx\0").unwrap();
    let kept = store.read().turns.remove(0).proof;
    assert_eq!(kept, noted);
    assert_eq!(unseen(&store.proof(kept.as_deref()).unwrap()), ["x"]);
}

/// While the files of one worktree are read, the turns of the others are taken.
#[test]
fn a_comparison_keeps_no_other_worktree_waiting() {
    let s = setup();
    commit(&s.root, "c");
    let other = s.root.with_file_name("other");
    let path = other.to_str().unwrap();
    run(&s.root, &["worktree", "add", "-q", path, "-b", "other"]);
    let store = s.store();
    let one = s.snapshots.comparing(&store, &id(&s.root));
    let held = lock(&one);
    std::thread::scope(|threads| {
        let slow = threads.spawn(|| take(&s.snapshots, &s.root, "slow", 1));
        let proofs = || {
            let turns = s.snapshots.history(&s.root, &id(&s.root)).unwrap();
            turns.iter().map(|t| t.proof.is_some()).collect::<Vec<_>>()
        };
        let started = Instant::now();
        while proofs().is_empty() && started.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(10));
        }
        // Kept, and a diff's base, before it is compared.
        assert_eq!(proofs(), [false]);
        assert!(take(&s.snapshots, &other, "quick", 2).proof.is_some());
        assert!(!slow.is_finished());
        drop(held);
        assert!(slow.join().unwrap().proof.is_some());
        assert_eq!(proofs(), [true]);
    });
    // No lock is kept for a worktree once it is compared.
    drop(one);
    let last = s.snapshots.comparing(&store, "last");
    assert_eq!(lock(&s.snapshots.comparing).len(), 1);
    drop(last);
}

/// Listed with the tree, not once the files can be compared.
#[test]
fn a_file_that_goes_while_a_turn_waits_to_be_compared_was_there() {
    let s = setup();
    s.write(".gitignore", "*.env\n");
    s.write("local.env", "mine");
    let id = id(&s.root);
    std::thread::scope(|threads| {
        let mut slow = None;
        s.snapshots.while_comparing(&s.root, &id, |waited| {
            slow = Some(threads.spawn(|| s.proof().1));
            let started = Instant::now();
            while !waited() && started.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(waited());
            std::fs::remove_file(s.root.join("local.env")).unwrap();
        });
        let proof = slow.unwrap().join().unwrap();
        assert_eq!(unseen(&proof), ["local.env"]);
        assert!(!proof.absent("local.env", &HashSet::new()));
        assert!(proof.absent("other", &HashSet::new()));
    });
}

/// What was there is listed through the snapshot's index, seeded from the user's: of any kind.
#[test]
fn a_split_or_a_sparse_index_proves_as_much() {
    for how in [
        &["update-index", "--split-index"][..],
        &["sparse-checkout", "set", "--cone", "--sparse-index", "in"],
    ] {
        let s = setup();
        s.write("in/a", "1");
        s.write("out/a", "1");
        s.write(".gitignore", "*.env\n");
        run(&s.root, &["add", "-A"]);
        commit(&s.root, "c");
        run(&s.root, how);
        s.write("in/x.env", "1");
        let (_, proof) = s.proof();
        assert!(proof.exact(b"in/a"), "{how:?}");
        let there = unseen(&proof);
        assert_eq!(there, ["in/x.env"], "{how:?}");
    }
}

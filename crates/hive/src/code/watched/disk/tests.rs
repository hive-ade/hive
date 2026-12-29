use std::time::Duration;

use super::Kind::{Changed, Created, Deleted};
use super::*;
use crate::code::tests::real_dir;

fn git(root: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status();
    assert!(status.unwrap().success(), "git {args:?}");
}

/// Makes the folder `root` a repository.
pub(crate) fn repo(root: &Path) {
    git(root, &["init", "-q"]);
}

/// A repository with `files`, and a [`Disk`] of it; nothing written later is missed.
fn disk(files: &[&str]) -> (tempfile::TempDir, Disk) {
    let dir = real_dir();
    repo(dir.path());
    for file in files {
        write(dir.path(), file, "1");
    }
    let later = SystemTime::now() + Duration::from_secs(60);
    let (disk, late) = Disk::new(dir.path(), None, later).unwrap();
    assert_eq!(late, []);
    (dir, disk)
}

fn write(root: &Path, name: &str, text: &str) {
    let path = root.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// The changes until all of `wanted` came (at most 20 s): exactly those, in any order.
async fn comes(disk: &mut Disk, wanted: &[(&str, Kind)]) {
    let mut got = Vec::new();
    let all = async {
        while got.len() < wanted.len() {
            disk.changed().await.unwrap();
            got.extend(tokio::task::block_in_place(|| disk.changes()));
        }
    };
    let done = tokio::time::timeout(Duration::from_secs(20), all).await;
    got.sort_by(|a, b| a.0.cmp(&b.0));
    let wanted = wanted.iter().map(|&(name, kind)| (name.to_owned(), kind));
    assert_eq!(got, wanted.collect::<Vec<Change>>(), "{done:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn files_made_written_and_deleted_are_told_of() {
    let (dir, mut disk) = disk(&["a.ts", "src/b.ts", "src/deep/c.ts", "z.ts"]);
    let root = dir.path();
    assert_eq!(disk.root(), root);
    write(root, "a.ts", "22");
    write(root, "new/n.ts", "1");
    comes(&mut disk, &[("a.ts", Changed), ("new/n.ts", Created)]).await;
    // The same length: when it was written says so.
    write(root, "a.ts", "33");
    comes(&mut disk, &[("a.ts", Changed)]).await;
    // A folder gone is each of its files.
    std::fs::remove_dir_all(root.join("src")).unwrap();
    comes(
        &mut disk,
        &[("src/b.ts", Deleted), ("src/deep/c.ts", Deleted)],
    )
    .await;
    std::fs::rename(root.join("z.ts"), root.join("y.ts")).unwrap();
    comes(&mut disk, &[("y.ts", Created), ("z.ts", Deleted)]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_git_ignores_is_not_told_of() {
    let (dir, mut disk) = disk(&["a.ts", "b.ts"]);
    let root = dir.path();
    // Ignored from now on: still there, so not deleted, and its changes are not told.
    write(root, ".gitignore", "b.ts\nout/\n");
    comes(&mut disk, &[(".gitignore", Created)]).await;
    write(root, "b.ts", "22");
    write(root, "out/x.ts", "1");
    write(root, "a.ts", "22");
    comes(&mut disk, &[("a.ts", Changed)]).await;
    // Listed again: it came.
    write(root, ".gitignore", "out/\n");
    comes(&mut disk, &[(".gitignore", Changed), ("b.ts", Created)]).await;
}

/// Without events: what each answer looks at.
#[tokio::test(flavor = "multi_thread")]
async fn each_file_is_told_of_once_by_what_it_is_now() {
    let (dir, mut disk) = disk(&["a.ts", "b.ts", "c.ts"]);
    let root = dir.path();
    let touched = |paths: &[&str]| Touched {
        paths: paths.iter().map(|&p| p.to_owned()).collect(),
        ..Touched::default()
    };
    write(root, "a.ts", "22");
    write(root, "b.ts", "22");
    // Only what was touched, and only once.
    let a = [("a.ts".to_owned(), Changed)];
    assert_eq!(disk.look(&touched(&["a.ts"]), None), a);
    assert_eq!(disk.look(&touched(&["a.ts", "c.ts"]), None), []);
    // Events lost: every file is looked at.
    let any = Touched {
        any: true,
        ..Touched::default()
    };
    let listing = disk.watcher.list().unwrap();
    assert_eq!(
        disk.look(&any, Some(listing)),
        [("b.ts".to_owned(), Changed)]
    );
    // Made and gone between two answers: nothing.
    assert_eq!(disk.look(&touched(&["never.ts"]), None), []);
    // A listing tells of one that no event named.
    write(root, "d.ts", "1");
    std::fs::remove_file(root.join("c.ts")).unwrap();
    let listing = disk.watcher.list().unwrap();
    assert_eq!(
        disk.look(&Touched::default(), Some(listing)),
        [("c.ts".to_owned(), Deleted), ("d.ts".to_owned(), Created)]
    );
    // A folder where a file was.
    std::fs::remove_file(root.join("d.ts")).unwrap();
    std::fs::create_dir(root.join("d.ts")).unwrap();
    assert_eq!(
        disk.look(&touched(&["d.ts"]), None),
        [("d.ts".to_owned(), Deleted)]
    );
}

/// Git lists a tracked file that is gone from the disk: it is told of only once it is back.
#[tokio::test(flavor = "multi_thread")]
async fn a_tracked_file_already_gone_is_not_told_of() {
    let dir = real_dir();
    let root = dir.path();
    repo(root);
    write(root, "gone.ts", "1");
    git(root, &["add", "gone.ts"]);
    std::fs::remove_file(root.join("gone.ts")).unwrap();
    let (mut disk, late) = Disk::new(root, None, SystemTime::UNIX_EPOCH).unwrap();
    assert_eq!(late, []);
    let listing = disk.watcher.list().unwrap();
    assert_eq!(listing.files, ["gone.ts"]);
    assert_eq!(disk.look(&Touched::default(), Some(listing)), []);
    write(root, "gone.ts", "1");
    comes(&mut disk, &[("gone.ts", Created)]).await;
}

/// Git failing (here its folder gone for a while) loses nothing: the next answer looks at all.
#[tokio::test(flavor = "multi_thread")]
async fn a_listing_that_fails_is_made_up_for() {
    let (dir, mut disk) = disk(&["a.ts"]);
    let root = dir.path();
    let (git, aside) = (root.join(".git"), real_dir());
    let away = aside.path().join("git");
    std::fs::rename(&git, &away).unwrap();
    write(root, "a.ts", "22");
    disk.again = true;
    assert_eq!(disk.changes(), []);
    assert!(disk.again);
    std::fs::rename(&away, &git).unwrap();
    let changes = disk.changes();
    assert!(
        changes.contains(&("a.ts".to_owned(), Changed)),
        "{changes:?}"
    );
    assert!(!disk.again);
}

#[tokio::test(flavor = "multi_thread")]
async fn files_written_while_it_started_are_told_of() {
    let dir = real_dir();
    repo(dir.path());
    write(dir.path(), "old.ts", "1");
    write(dir.path(), "new.ts", "1");
    let hour = Duration::from_secs(3600);
    let since = SystemTime::now() - hour;
    let old = std::fs::File::options()
        .write(true)
        .open(dir.path().join("old.ts"));
    old.unwrap().set_modified(since - hour).unwrap();
    let (_, late) = Disk::new(dir.path(), None, since).unwrap();
    assert_eq!(late, [("new.ts".to_owned(), Changed)]);
}

/// A folder project (no repository) is listed with the empty one beside it.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_is_no_repository_is_followed_too() {
    let (dir, plain) = (real_dir(), real_dir());
    git(plain.path(), &["init", "-q", "--bare"]);
    assert!(Disk::new(dir.path(), None, SystemTime::now()).is_err());
    let later = SystemTime::now() + Duration::from_secs(60);
    let (mut disk, _) = Disk::new(dir.path(), Some(plain.path()), later).unwrap();
    write(dir.path(), "a.ts", "1");
    comes(&mut disk, &[("a.ts", Created)]).await;
}

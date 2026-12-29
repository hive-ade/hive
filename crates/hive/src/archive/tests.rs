use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::os::unix::fs::{PermissionsExt, symlink};

use hive_protocol::ArchiveRisk;

use super::*;
use crate::disk_use::Bounds;
use crate::git::{self, fake};
use crate::health::tests::{commit, run};

/// A project with a worktree `w` on the branch `worktree-w`, one commit of its own, and Hive's
/// folder apart.
struct Setup {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    path: PathBuf,
    archives: Archives,
}

fn setup() -> Setup {
    let tmp = tempfile::tempdir().unwrap();
    let base = crate::paths::canonical(tmp.path()).unwrap();
    let root = base.join("repo");
    std::fs::create_dir(&root).unwrap();
    run(&root, &["init", "-q", "-b", "main"]);
    std::fs::write(root.join(".gitignore"), "ignored/\n*.log\n").unwrap();
    std::fs::create_dir(root.join("d")).unwrap();
    for name in [
        "kept",
        "edited",
        "both",
        "gone",
        "unstaged gone",
        "run",
        "d/x",
    ] {
        std::fs::write(root.join(name), format!("{name}\n")).unwrap();
    }
    symlink("kept", root.join("link")).unwrap();
    run(&root, &["add", "."]);
    run(&root, &["commit", "-q", "-m", "first"]);
    let path = root.join(".claude/worktrees/w");
    let at = path.to_str().unwrap();
    run(&root, &["worktree", "add", "-q", "-b", "worktree-w", at]);
    commit(&path, "own");
    Setup {
        root,
        path,
        archives: Archives::new(base.join("hive/archives")),
        _tmp: tmp,
    }
}

/// Every kind of change git knows, and names it quotes.
fn change(path: &Path) {
    let write = |name: &str, text: &str| std::fs::write(path.join(name), text).unwrap();
    write("edited", "edited 2\n");
    write("both", "both staged\n");
    write("staged new", "s\n");
    run(path, &["rm", "-q", "gone"]);
    run(path, &["add", "both", "staged new"]);
    write("both", "both staged, then changed\n");
    std::fs::remove_file(path.join("unstaged gone")).unwrap();
    write("não\nrastreado \u{202e}", "u\n");
    write("empty", "");
    std::fs::write(path.join("binary"), [0, 255, 10, 13, 10]).unwrap();
    let mode = |name: &str, mode| {
        std::fs::set_permissions(path.join(name), PermissionsExt::from_mode(mode)).unwrap();
    };
    mode("run", 0o755);
    write("secret", "k\n");
    mode("secret", 0o600);
    std::fs::remove_file(path.join("link")).unwrap();
    symlink("nowhere at all", path.join("link")).unwrap();
    symlink("d", path.join("new link")).unwrap();
    // A folder becomes a file, and a file a folder.
    std::fs::remove_dir_all(path.join("d")).unwrap();
    write("d", "a file now\n");
    std::fs::remove_file(path.join("kept")).unwrap();
    std::fs::create_dir(path.join("kept")).unwrap();
    write("kept/in", "in\n");
}

/// What a worktree is: its files, links and permissions, then what git says of it.
type State = (BTreeMap<PathBuf, (u32, Vec<u8>)>, Vec<Vec<u8>>);

fn state(path: &Path) -> State {
    let mut files = BTreeMap::new();
    let mut folders = vec![path.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let at = entry.unwrap().path();
            let meta = at.symlink_metadata().unwrap();
            if meta.is_dir() {
                folders.push(at);
                continue;
            }
            let bytes = match std::fs::read_link(&at) {
                Ok(target) => target.into_os_string().into_encoded_bytes(),
                Err(_) => std::fs::read(&at).unwrap(),
            };
            let name = at.strip_prefix(path).unwrap().to_owned();
            files.insert(name, (crate::mode::of(&meta), bytes));
        }
    }
    files.remove(Path::new(".git"));
    let said = |args: &[&str]| git::output(path, args, &[0, 1]).unwrap();
    let git = vec![
        said(&["rev-parse", "HEAD"]),
        said(&["symbolic-ref", "-q", "HEAD"]),
        said(&["ls-files", "--stage", "-z"]),
        said(&["status", "--porcelain", "-z", "--untracked-files=all"]),
    ];
    (files, git)
}

impl Setup {
    fn token(&self) -> String {
        self.archives.look(&self.root, &self.path).unwrap().token
    }

    /// What the plan names as not kept, with why.
    fn lost(&self) -> Vec<(String, String)> {
        let look = self.archives.look(&self.root, &self.path).unwrap();
        look.not_kept.into_iter().map(|f| (f.path, f.why)).collect()
    }

    /// The refs Hive has in the project, with their commits.
    fn held(&self) -> Vec<String> {
        let list = [
            "for-each-ref",
            "--format=%(objectname) %(refname)",
            "refs/hive",
        ];
        let out = git::output(&self.root, &list, &[0]).unwrap();
        let out = String::from_utf8(out).unwrap();
        out.lines().map(str::to_owned).collect()
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.path.join(name), text).unwrap();
    }

    /// Where git keeps what is this worktree's alone.
    fn git_dir(&self) -> PathBuf {
        let out = git::output(&self.path, &["rev-parse", "--absolute-git-dir"], &[0]).unwrap();
        PathBuf::from(git::os_string(out.trim_ascii_end()))
    }

    /// A submodule `sub` checked out in the worktree, committed.
    fn submodule(&self) {
        let sub = self.root.parent().unwrap().join("sub");
        std::fs::create_dir(&sub).unwrap();
        run(&sub, &["init", "-q"]);
        commit(&sub, "s");
        let from = sub.to_str().unwrap();
        let allow = "protocol.file.allow=always";
        let add = ["-c", allow, "submodule", "add", "-q", from, "sub"];
        run(&self.path, &add);
        run(&self.path, &["commit", "-q", "-m", "sub"]);
    }

    fn remove(&self) -> io::Result<()> {
        worktree::remove_path(&self.root, &self.path, true)
    }

    fn ask<'a>(&'a self, token: &'a str) -> Ask<'a> {
        Ask {
            root: &self.root,
            path: &self.path,
            token,
            session: None,
            now_ms: 1000,
        }
    }

    /// Archives the worktree, as `ArchiveWorktree` does; its id.
    fn archive(&self) -> io::Result<u64> {
        let token = self.token();
        self.archives
            .archive(self.ask(&token), &|| Ok(()), &|| self.remove())?;
        assert!(!self.path.exists());
        Ok(self.archives.list().0[0].id)
    }

    /// Restores the archive `id` as planned.
    fn restore(&self, id: u64) -> io::Result<Back> {
        let back = self.archives.plan(id, &self.root)?;
        let to = (back.path.as_str(), back.branch.as_deref());
        self.archives.restore(id, &self.root, to, 2000)?;
        Ok(back)
    }

    /// What is in Hive's folder of archives.
    fn left(&self) -> Vec<String> {
        let entries = std::fs::read_dir(&self.archives.root).into_iter().flatten();
        entries
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    fn branch(&self, name: &str) -> Option<String> {
        worktree::commit_of(&self.root, &format!("refs/heads/{name}"))
    }

    /// Fails as `archive` does, the worktree untouched and nothing kept.
    fn refused(&self, why: &str) {
        let before = state(&self.path);
        let err = self.archives.look(&self.root, &self.path).unwrap_err();
        assert!(err.to_string().contains(why), "{err}");
        let ask = self.ask("t");
        let err = (self.archives).archive(ask, &|| Ok(()), &|| self.remove());
        assert!(err.unwrap_err().to_string().contains(why));
        assert_eq!(state(&self.path), before);
        assert_eq!(self.left(), [""; 0]);
    }
}

#[test]
fn a_worktree_comes_back_as_it_was() {
    let s = setup();
    change(&s.path);
    let before = state(&s.path);
    let refs = git::output(&s.root, &["for-each-ref"], &[0]).unwrap();
    let look = s.archives.look(&s.root, &s.path).unwrap();
    assert_eq!(look.branch.as_deref(), Some("worktree-w"));
    assert_eq!((look.not_kept, look.more, look.notes), (vec![], 0, vec![]));
    // The folder's file and the one in its place each counted.
    assert_eq!(look.changed, 16);
    // Looking keeps nothing and changes nothing.
    assert_eq!(state(&s.path), before);
    assert_eq!(s.left(), [""; 0]);

    let session = Session {
        id: "s-1".into(),
        title: "Fix it".into(),
    };
    let token = s.token();
    let ask = Ask {
        session: Some(&session),
        ..s.ask(&token)
    };
    let archived = s.archives.archive(ask, &|| Ok(()), &|| s.remove());
    archived.unwrap();
    assert!(!s.path.exists());
    assert_eq!(s.left(), ["1000"]);
    let (listed, error) = s.archives.list();
    assert_eq!(error, None);
    let archive = &listed[0];
    assert!(archive.bytes > 100);
    let expected = Archive {
        id: 1000,
        project: s.root.to_str().unwrap().into(),
        path: s.path.to_str().unwrap().into(),
        name: "w".into(),
        branch: Some("worktree-w".into()),
        session: Some("Fix it".into()),
        changed: 16,
        archived_ms: 1000,
        restored_ms: None,
        bytes: archive.bytes,
    };
    assert_eq!(*archive, expected);
    let dir = s.archives.dir(1000);
    let mode = |path: &Path| crate::mode::of(&path.metadata().unwrap()) & 0o777;
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(&dir.join(RECORD)), 0o600);
    assert_eq!(mode(&dir.join(BUNDLE)), 0o600);

    let back = s.restore(1000).unwrap();
    let expected = Back {
        path: s.path.to_str().unwrap().into(),
        branch: Some("worktree-w".into()),
        resume: Some("s-1".into()),
        notes: vec![],
    };
    assert_eq!(back, expected);
    assert_eq!(state(&s.path), before);
    // No ref of the user's was made, and the archive stays, with Hive's own on what it builds on.
    let main = s.branch("main").unwrap();
    assert_eq!(s.held(), [format!("{main} refs/hive/archives/1000/0")]);
    let restored = s.archives.list().0.remove(0);
    assert_eq!(restored.restored_ms, Some(2000));

    s.archives.delete(1000).unwrap();
    assert_eq!(s.left(), [""; 0]);
    assert_eq!(git::output(&s.root, &["for-each-ref"], &[0]).unwrap(), refs);
    // Deleted already: as wanted.
    s.archives.delete(1000).unwrap();
    let gone = s.archives.plan(1000, &s.root).unwrap_err();
    assert_eq!(gone.to_string(), "This archive is no longer there");
}

#[test]
fn a_clean_worktree_comes_back_too() {
    let s = setup();
    let before = state(&s.path);
    assert_eq!(s.archives.look(&s.root, &s.path).unwrap().changed, 0);
    let id = s.archive().unwrap();
    s.restore(id).unwrap();
    assert_eq!(state(&s.path), before);
}

#[test]
fn it_survives_the_branch_deleted_and_gc() {
    let s = setup();
    change(&s.path);
    let before = state(&s.path);
    let id = s.archive().unwrap();
    run(&s.root, &["branch", "-D", "worktree-w"]);
    run(&s.root, &["reflog", "expire", "--expire=now", "--all"]);
    run(&s.root, &["gc", "-q", "--prune=now"]);
    let own = String::from_utf8(before.1[0].clone()).unwrap();
    assert_eq!(worktree::commit_of(&s.root, own.trim()), None);
    let back = s.restore(id).unwrap();
    let note = format!("worktree-w was deleted: it is made again at {}.", &own[..7]);
    assert_eq!(back.notes, [note]);
    assert_eq!(state(&s.path), before);
}

#[test]
fn one_on_no_branch_comes_back_on_none() {
    let s = setup();
    run(&s.path, &["checkout", "-q", "--detach"]);
    commit(&s.path, "loose");
    let before = state(&s.path);
    assert_eq!(s.archives.look(&s.root, &s.path).unwrap().branch, None);
    let id = s.archive().unwrap();
    run(&s.root, &["gc", "-q", "--prune=now"]);
    let back = s.restore(id).unwrap();
    assert_eq!(back.branch, None);
    assert!(back.notes[0].starts_with("It was on no branch: it comes back at "));
    assert_eq!(state(&s.path), before);
}

#[test]
fn a_branch_that_moved_is_left_alone() {
    let s = setup();
    change(&s.path);
    let before = state(&s.path);
    let id = s.archive().unwrap();
    run(&s.root, &["branch", "-f", "worktree-w", "main"]);
    let moved = s.branch("worktree-w");
    let back = s.restore(id).unwrap();
    assert_eq!(back.branch.as_deref(), Some("worktree-w-restored"));
    assert!(back.notes[0].starts_with("worktree-w moved since: it is at "));
    assert!(back.notes[0].ends_with("and worktree-w is not touched."));
    assert_eq!(s.branch("worktree-w"), moved);
    let after = state(&s.path);
    assert_eq!((&after.0, &after.1[0]), (&before.0, &before.1[0]));
    // Asked again: both names are taken now.
    let again = s.archives.plan(id, &s.root).unwrap();
    assert_eq!(again.branch.as_deref(), Some("worktree-w-restored-2"));
}

#[test]
fn a_branch_checked_out_elsewhere_and_a_path_taken_are_left_alone() {
    let s = setup();
    change(&s.path);
    let files = state(&s.path).0;
    let session = Session {
        id: "s-1".into(),
        title: "Fix it".into(),
    };
    let token = s.token();
    let ask = Ask {
        session: Some(&session),
        ..s.ask(&token)
    };
    let archived = s.archives.archive(ask, &|| Ok(()), &|| s.remove());
    archived.unwrap();
    let other = s.root.join("other");
    let at = other.to_str().unwrap();
    run(&s.root, &["worktree", "add", "-q", at, "worktree-w"]);
    std::fs::create_dir_all(&s.path).unwrap();
    std::fs::write(s.path.join("mine"), "m").unwrap();
    let back = s.restore(1000).unwrap();
    let path = s.path.display();
    assert_eq!(back.path, format!("{path}-restored"));
    assert_eq!(back.branch.as_deref(), Some("worktree-w-restored"));
    assert_eq!(back.resume, None);
    assert_eq!(
        back.notes[0],
        format!(
            "{path} is taken: it comes back in {path}-restored, and what is there is not touched."
        )
    );
    assert!(back.notes[1].starts_with(&format!("worktree-w is checked out in {at}: ")));
    assert_eq!(
        back.notes[2],
        "Its Claude session “Fix it” goes on only in the folder it was in."
    );
    assert_eq!(state(Path::new(&back.path)).0, files);
    assert_eq!(std::fs::read(s.path.join("mine")).unwrap(), b"m");
    // A worktree whose folder is gone still has its place.
    std::fs::remove_dir_all(&back.path).unwrap();
    let again = s.archives.plan(1000, &s.root).unwrap();
    assert_eq!(again.path, format!("{path}-restored-2"));
}

#[test]
fn a_restore_does_only_what_was_planned() {
    let s = setup();
    let id = s.archive().unwrap();
    let path = s.path.to_str().unwrap();
    for to in [
        (path, None),
        (path, Some("main")),
        ("/elsewhere", Some("worktree-w")),
    ] {
        let refused = s.archives.restore(id, &s.root, to, 2000).unwrap_err();
        assert_eq!(refused.to_string(), REPLAN);
    }
    assert!(!s.path.exists());
    let (names, all) = (|_: &str| true, |name: &str| !name.ends_with("-99"));
    let none = beside("a", &names).unwrap_err().to_string();
    assert_eq!(none, "a and every name beside it are taken");
    assert_eq!(beside("a", &all).unwrap(), "a-restored-99");
}

#[test]
fn what_is_not_kept_is_named_and_confirmed() {
    let s = setup();
    run(&s.root, &["init", "-q", "sub"]);
    commit(&s.root.join("sub"), "s");
    std::fs::create_dir(s.path.join("ignored")).unwrap();
    std::fs::write(s.path.join("ignored/x"), "x").unwrap();
    std::fs::write(s.path.join("a.log"), "x").unwrap();
    std::fs::write(s.path.join(".hive-restore-7.tmp"), "x").unwrap();
    let nested = s.path.join("nested");
    std::fs::rename(s.root.join("sub"), &nested).unwrap();
    let look = s.archives.look(&s.root, &s.path).unwrap();
    let kept = |path: &str, why: &str| KeptFile {
        path: path.into(),
        why: why.into(),
    };
    let ignored = "git ignores it";
    let mut named = look.not_kept.clone();
    named.sort_by(|a, b| a.path.cmp(&b.path));
    assert_eq!(
        named,
        [
            kept(
                ".hive-restore-7.tmp",
                "a restore left it beside another file"
            ),
            kept("a.log", ignored),
            kept("ignored/", ignored),
            kept("nested/", NESTED),
        ]
    );
    // The same again, and another once something else would be lost.
    assert_eq!(s.token(), look.token);
    std::fs::write(s.path.join("b.log"), "x").unwrap();
    assert_ne!(s.token(), look.token);
    let refused = (s.archives).archive(s.ask(&look.token), &|| Ok(()), &|| s.remove());
    assert_eq!(refused.unwrap_err().to_string(), CHANGED);
    assert!(s.path.join("b.log").exists());
    assert_eq!(s.left(), [""; 0]);
    let closed = s.path.join("ignored");
    let mode = |mode| std::fs::set_permissions(&closed, PermissionsExt::from_mode(mode)).unwrap();
    mode(0o000);
    let look = s.archives.look(&s.root, &s.path);
    mode(0o755);
    let unread = kept("ignored/", "Hive cannot read it");
    assert!(look.unwrap().not_kept.contains(&unread));
    // Only the first ones are named.
    for n in 0..200 {
        std::fs::write(s.path.join(format!("{n}.log")), "x").unwrap();
    }
    let look = s.archives.look(&s.root, &s.path).unwrap();
    assert_eq!((look.not_kept.len(), look.more), (200, 5));
}

/// Why something is not kept, as the user reads it.
const NESTED: &str = "a repository of its own: only the commit git has for it here is kept";
const MODULE: &str = "a submodule's repository: commits and branches only it has are not kept";
const UNMADE: &str = "files where a submodule goes, which is not checked out";
const REPOSITORY: &str = "a repository among files of this one: git keeps nothing of it";
const SPECIAL: &str = "not a file: a socket, a pipe or a device";
const OWN_REF: &str = "a ref of this worktree alone";

fn named(path: &str, why: &str) -> (String, String) {
    (path.into(), why.into())
}

#[test]
fn a_submodule_is_named_and_so_is_what_one_not_checked_out_left() {
    let s = setup();
    s.submodule();
    assert_eq!(s.lost(), [named("sub/", NESTED)]);
    // Its commits stay in the worktree's own folder of `.git`, which goes with it.
    run(&s.path, &["submodule", "deinit", "-q", "-f", "sub"]);
    assert_eq!(s.lost(), [named("sub/", MODULE)]);
    // Git looks at nothing under it.
    s.write("sub/notes.txt", "precious");
    assert_eq!(s.lost(), [named("sub/", UNMADE), named("sub/", MODULE)]);
    std::fs::remove_dir_all(s.git_dir().join("modules")).unwrap();
    std::fs::remove_file(s.path.join("sub/notes.txt")).unwrap();
    std::fs::create_dir_all(s.path.join("sub/empty/too")).unwrap();
    assert_eq!(s.lost(), []);
    let id = s.archive().unwrap();
    s.restore(id).unwrap();
    assert!(s.path.join("sub").is_dir());
}

#[test]
fn a_repository_over_tracked_files_and_what_is_no_file_are_named() {
    let s = setup();
    // One git can read, one it cannot, and a file of that name.
    run(&s.path.join("d"), &["init", "-q"]);
    commit(&s.path.join("d"), "nested");
    std::fs::create_dir_all(s.path.join("fix/.git")).unwrap();
    s.write("fix/.git/data", "x");
    s.write("fix/file", "y");
    std::fs::create_dir(s.path.join("other")).unwrap();
    s.write("other/.git", "z");
    s.write("other/file", "y");
    let pipe = s.path.join("pipe");
    nix::unistd::mkfifo(&pipe, nix::sys::stat::Mode::S_IRWXU).unwrap();
    let lost = s.lost();
    for name in ["d/.git/", "fix/.git/", "other/.git"] {
        assert!(lost.contains(&named(name, REPOSITORY)), "{lost:?}");
    }
    assert!(lost.contains(&named("pipe", SPECIAL)), "{lost:?}");
}

#[test]
fn a_file_its_filter_changes_or_cannot_make_again_is_kept_whole() {
    let s = setup();
    s.write(
        ".gitattributes",
        "*.nb filter=strip\n*.big filter=pointer\n",
    );
    // As nbstripout: git has less than the disk.
    run(&s.path, &["config", "filter.strip.clean", "grep -v OUTPUT"]);
    run(&s.path, &["config", "filter.strip.smudge", "cat"]);
    // As Git LFS once its content was pruned: git has a pointer, and cannot make the file.
    // Not named `lfs`: the machine's own git config may have that one, which would win.
    run(&s.path, &["config", "filter.pointer.clean", "wc -c"]);
    run(&s.path, &["config", "filter.pointer.smudge", "false"]);
    run(&s.path, &["config", "filter.pointer.required", "true"]);
    let old = std::time::SystemTime::now() - Duration::from_secs(3600);
    for (name, text) in [("a.nb", "cell\nOUTPUT precious\n"), ("a.big", "content\n")] {
        s.write(name, text);
        let file = std::fs::File::options().write(true).open(s.path.join(name));
        file.unwrap().set_modified(old).unwrap();
    }
    run(&s.path, &["add", "."]);
    run(&s.path, &["commit", "-q", "-m", "filtered"]);
    let before = state(&s.path);
    assert_eq!(before.1[3], b"");
    assert_eq!(s.lost(), []);
    let id = s.archive().unwrap();
    s.restore(id).unwrap();
    // Git was told no size or time of either, whenever they were written: its next look reads
    // them through their filters, and finds them unchanged.
    let entries = ["ls-files", "--debug", "a.big", "a.nb"];
    let entries = String::from_utf8(git::output(&s.path, &entries, &[0]).unwrap()).unwrap();
    assert_eq!(entries.matches("size: 0\t").count(), 2, "{entries}");
    assert_eq!(state(&s.path), before);
}

#[test]
fn what_would_be_lost_and_is_new_stops_the_archive() {
    let s = setup();
    for n in 0..210 {
        s.write(&format!("{n:03}.log"), "x");
    }
    let token = s.token();
    // Past the names the dialog showed too.
    let script = || std::fs::write(s.path.join("zzz.log"), "new");
    let failed = s.archives.archive(s.ask(&token), &script, &|| s.remove());
    let failed = failed.unwrap_err().to_string();
    assert_eq!(
        failed,
        format!("{MEANWHILE}: zzz.log is new, and would be lost")
    );
    assert!(s.path.join("zzz.log").exists());
    assert_eq!(s.left(), [""; 0]);
    // Git was told meanwhile to ignore a file, which changed.
    s.write("mine", "1");
    let token = s.token();
    let script = || {
        std::fs::write(s.root.join(".git/info/exclude"), "mine\n")?;
        std::fs::write(s.path.join("mine"), "2")
    };
    let failed = s.archives.archive(s.ask(&token), &script, &|| s.remove());
    assert!(failed.unwrap_err().to_string().starts_with(MEANWHILE));
    assert_eq!(std::fs::read(s.path.join("mine")).unwrap(), b"2");
}

#[test]
fn a_series_half_done_is_refused() {
    let s = setup();
    for n in ["1", "2", "3"] {
        s.write("own", n);
        run(&s.path, &["commit", "-q", "-am", n]);
    }
    run(&s.path, &["checkout", "-q", "-b", "onto", "HEAD~3"]);
    s.write("own", "x");
    run(&s.path, &["commit", "-q", "-am", "x"]);
    let pick = ["cherry-pick", "worktree-w~3..worktree-w"];
    git::output(&s.path, &pick, &[1]).unwrap();
    s.write("own", "resolved");
    run(&s.path, &["commit", "-q", "-am", "resolved"]);
    assert!(!s.git_dir().join("CHERRY_PICK_HEAD").exists());
    s.refused("A cherry-pick or a revert of several commits is in progress");
}

#[test]
fn permissions_are_kept_and_what_is_this_worktrees_alone_is_named() {
    let s = setup();
    let mode = |name: &str, mode| {
        let mode = PermissionsExt::from_mode(mode);
        std::fs::set_permissions(s.path.join(name), mode).unwrap();
    };
    // Of a file git has as it is.
    mode("kept", 0o600);
    mode("run", 0o444);
    run(&s.path, &["update-ref", "refs/worktree/mine", "HEAD"]);
    assert_eq!(s.lost(), [named("refs/worktree/mine", OWN_REF)]);
    run(&s.path, &["update-ref", "-d", "refs/worktree/mine"]);
    let note = |s: &Setup| s.archives.look(&s.root, &s.path).unwrap().notes;
    assert_eq!(note(&s), [""; 0]);
    run(&s.root, &["config", "extensions.worktreeConfig", "true"]);
    run(&s.path, &["config", "--worktree", "user.name", "Other"]);
    let own = "Its own settings (git config --worktree) are not kept.";
    assert_eq!(note(&s), [own]);
    let before = state(&s.path);
    let id = s.archive().unwrap();
    s.restore(id).unwrap();
    assert_eq!(state(&s.path), before);
}

#[test]
fn a_name_the_disk_spells_otherwise_is_kept_and_another_of_the_same_file_is_named() {
    let s = setup();
    s.write(".gitignore", "*.log\n");
    std::fs::create_dir_all(s.path.join("dir")).unwrap();
    s.write("dir/in", "1");
    s.write("name", "2");
    run(&s.path, &["add", "-A"]);
    run(&s.path, &["commit", "-q", "-m", "names"]);
    // Git may go on with the old spelling, where the disk takes both for one.
    std::fs::rename(s.path.join("name"), s.path.join("Name")).unwrap();
    std::fs::rename(s.path.join("dir"), s.path.join("Dir")).unwrap();
    assert_eq!(s.lost(), []);
    // The same file under a name git ignores goes: a restore does not link it again.
    std::fs::hard_link(s.path.join("Name"), s.path.join("x.log")).unwrap();
    assert_eq!(
        s.lost(),
        [("x.log".to_owned(), "git ignores it".to_owned())]
    );
    // An accent in one character, or in two.
    let (one, two) = ("\u{e9}".as_bytes(), "e\u{301}".as_bytes());
    let alike = left_out::alike;
    assert!(alike(one, two, true) && alike(b"a", b"A", false));
    assert!(!alike(one, two, false) && !alike(one, b"x", true) && !alike(b"a", b"b", true));
}

#[test]
fn a_restore_goes_through_no_link() {
    let mut s = setup();
    let (folder, elsewhere) = (
        s.root.with_file_name("out"),
        s.root.with_file_name("elsewhere"),
    );
    s.path = folder.join("w");
    let at = s.path.to_str().unwrap();
    run(&s.root, &["worktree", "add", "-q", "-b", "out", at]);
    let id = s.archive().unwrap();
    let to = (s.path.to_str().unwrap(), Some("out"));
    std::fs::remove_dir_all(&folder).unwrap();
    std::fs::create_dir(&elsewhere).unwrap();
    let why = " is a link, or no folder: the worktree does not come back through it";
    let refused = |err: io::Error| assert!(err.to_string().ends_with(why), "{err}");
    // A folder that is gone is no obstacle, but a link put there while the archive is read is.
    s.archives.plan(id, &s.root).unwrap();
    {
        let link = format!("ln -s '{}' '{}'", elsewhere.display(), folder.display());
        let _fake = fake::before("unbundle", &link);
        refused(s.archives.restore(id, &s.root, to, 2000).unwrap_err());
    }
    assert!(folder.is_symlink());
    refused(s.archives.plan(id, &s.root).unwrap_err());
    refused(s.archives.restore(id, &s.root, to, 2000).unwrap_err());
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
    let path = s.path.display().to_string();
    for odd in [
        "w".to_owned(),
        format!("{path}/../w"),
        format!("{path}/./w"),
    ] {
        let err = straight(Path::new(&odd)).unwrap_err().to_string();
        assert!(err.ends_with(" is not where a worktree was"), "{err}");
    }
}

#[test]
fn a_branch_git_would_take_for_an_option_is_refused() {
    let s = setup();
    run(&s.path, &["update-ref", "refs/heads/-x", "HEAD"]);
    run(&s.path, &["symbolic-ref", "HEAD", "refs/heads/-x"]);
    s.refused("\"-x\" is not a branch name git accepts");
}

#[test]
fn a_restore_runs_no_hook_that_could_stop_it() {
    let s = setup();
    change(&s.path);
    let before = state(&s.path);
    let hooks = s.root.join(".git/hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    let hook = hooks.join("post-checkout");
    crate::program::write_program(&hook, "#!/bin/sh\nexit 1\n");
    let id = s.archive().unwrap();
    let back = s.restore(id).unwrap();
    assert_eq!(back.path, s.path.to_str().unwrap());
    assert_eq!(state(&s.path), before);
}

#[test]
fn what_git_converts_or_was_told_not_to_see_is_kept_as_it_is() {
    let s = setup();
    let write = |name: &str, text: &str| std::fs::write(s.path.join(name), text).unwrap();
    write(
        ".gitattributes",
        "*.txt text eol=lf\n*.id ident\n*.up filter=up\n",
    );
    write("a.txt", "one\ntwo\n");
    write("b.id", "$Id$\n");
    write("c.up", "loud\n");
    write("d.up", "loud\n");
    // Older than the index: git goes by its date, as for a file no one touched for a while.
    let old = std::time::SystemTime::now() - Duration::from_secs(3600);
    let untouched = std::fs::File::options()
        .write(true)
        .open(s.path.join("c.up"));
    untouched.unwrap().set_modified(old).unwrap();
    run(&s.path, &["config", "filter.up.clean", "tr a-z A-Z"]);
    run(&s.path, &["config", "filter.up.smudge", "tr A-Z a-z"]);
    run(&s.path, &["add", "."]);
    run(&s.path, &["commit", "-q", "-m", "attributes"]);
    // Both line endings, which git would make one of.
    write("a.txt", "one\r\ntwo\n");
    write("b.id", "$Id: mine $\n");
    write("d.up", "Louder\n");
    write("edited", "edited out of git's sight\n");
    write("both", "skipped\n");
    run(&s.path, &["update-index", "--assume-unchanged", "edited"]);
    run(&s.path, &["update-index", "--skip-worktree", "both"]);
    // Hidden, and not there: as git has it.
    run(&s.path, &["update-index", "--skip-worktree", "kept"]);
    std::fs::remove_file(s.path.join("kept")).unwrap();
    let mut before = state(&s.path).0;
    let id = s.archive().unwrap();
    // As the disk has them, not git.
    let bundle = s.archives.dir(id).join(BUNDLE);
    let scratch = s.archives.scratch(&s.root).unwrap();
    let record = s.archives.read(id).unwrap();
    let ids = (record.files.as_str(), record.staged.as_str());
    scratch.load(&s.root, &bundle, ids).unwrap();
    let blob = |name: &str| {
        let bare = scratch.dir.join("git/store.git");
        let object = format!("{}:{name}", record.files);
        git::output(&bare, &["cat-file", "blob", &object], &[0]).unwrap()
    };
    assert_eq!(blob("c.up"), b"loud\n");
    assert_eq!(blob("d.up"), b"Louder\n");
    drop(scratch);
    s.restore(id).unwrap();
    before.insert("kept".into(), (0o100_644, b"kept\n".to_vec()));
    assert_eq!(state(&s.path).0, before);
}

#[test]
fn a_hidden_link_is_kept_as_it_is() {
    let s = setup();
    run(&s.path, &["update-index", "--assume-unchanged", "link"]);
    std::fs::remove_file(s.path.join("link")).unwrap();
    symlink("elsewhere", s.path.join("link")).unwrap();
    let before = state(&s.path).0;
    let id = s.archive().unwrap();
    s.restore(id).unwrap();
    assert_eq!(state(&s.path).0, before);
}

#[test]
fn a_shallow_clone_and_a_sparse_checkout_are_kept() {
    let s = setup();
    let clone = s.root.parent().unwrap().join("clone");
    commit(&s.root, "second");
    let from = format!("file://{}", s.root.display());
    let to = clone.to_str().unwrap();
    run(&s.root, &["clone", "-q", "--depth", "1", &from, to]);
    let path = clone.join("w");
    run(
        &clone,
        &["worktree", "add", "-q", "-b", "w", path.to_str().unwrap()],
    );
    commit(&path, "own");
    change(&path);
    let before = state(&path);
    let s = Setup {
        root: clone,
        path,
        ..s
    };
    let id = s.archive().unwrap();
    run(&s.root, &["branch", "-D", "w"]);
    s.restore(id).unwrap();
    assert_eq!(state(&s.path), before);

    run(&s.path, &["reset", "-q", "--hard"]);
    run(&s.path, &["clean", "-q", "-fd"]);
    let mut whole = state(&s.path).0;
    let sparse = ["sparse-checkout", "set", "--no-cone", "/edited"];
    run(&s.path, &sparse);
    assert!(!s.path.join("kept").exists());
    std::fs::write(s.path.join("edited"), "sparse\n").unwrap();
    let look = s.archives.look(&s.root, &s.path).unwrap();
    assert!(look.notes[0].starts_with("Its sparse checkout is not kept"));
    let id = s.archive().unwrap();
    s.restore(id).unwrap();
    whole.get_mut(Path::new("edited")).unwrap().1 = b"sparse\n".to_vec();
    assert_eq!(state(&s.path).0, whole);
}

#[test]
fn what_cannot_be_kept_is_refused() {
    let s = setup();
    run(&s.root, &["worktree", "lock", s.path.to_str().unwrap()]);
    s.refused("This worktree is locked");
    run(&s.root, &["worktree", "unlock", s.path.to_str().unwrap()]);
    run(&s.path, &["bisect", "start"]);
    s.refused("A bisect is in progress");
    run(&s.path, &["bisect", "reset"]);
    let inside = s.path.join("inside");
    run(
        &s.root,
        &["worktree", "add", "-q", inside.to_str().unwrap()],
    );
    s.refused("It holds the worktree ");
    run(&s.root, &["worktree", "remove", inside.to_str().unwrap()]);
    let git_dir = git::output(&s.path, &["rev-parse", "--absolute-git-dir"], &[0]).unwrap();
    let git_dir = PathBuf::from(git::os_string(git_dir.trim_ascii_end()));
    std::fs::write(git_dir.join("MERGE_HEAD"), "x").unwrap();
    s.refused("A merge is in progress");
    std::fs::remove_file(git_dir.join("MERGE_HEAD")).unwrap();
    run(&s.path, &["checkout", "-q", "--orphan", "new"]);
    let err = s.archives.look(&s.root, &s.path).unwrap_err();
    assert_eq!(err.to_string(), "This worktree has no commit yet");
}

#[test]
fn a_folder_that_cannot_be_looked_into_is_refused() {
    let s = setup();
    let folder = s.path.join("d");
    let mode = |mode| std::fs::set_permissions(&folder, PermissionsExt::from_mode(mode)).unwrap();
    // Its tracked file is seen, but what else it has is not.
    mode(0o100);
    let err = s.archives.look(&s.root, &s.path).unwrap_err();
    mode(0o755);
    let why = "Hive could not look into every folder of this worktree";
    assert_eq!(err.to_string(), why);
    s.archives.look(&s.root, &s.path).unwrap();
}

#[test]
fn a_worktree_without_an_index_and_outside_the_project_comes_back() {
    let mut s = setup();
    s.path = s.root.with_file_name("elsewhere");
    let at = s.path.to_str().unwrap();
    run(&s.root, &["worktree", "add", "-q", "-b", "out", at]);
    let index = git::output(&s.path, &["rev-parse", "--git-path", "index"], &[0]).unwrap();
    std::fs::remove_file(s.path.join(git::os_string(index.trim_ascii_end()))).unwrap();
    let before = state(&s.path).0;
    let id = s.archive().unwrap();
    s.restore(id).unwrap();
    assert_eq!(state(&s.path).0, before);
    // Nothing is staged, as before: git has every file as deleted, and new.
    let staged = git::output(&s.path, &["ls-files"], &[0]).unwrap();
    assert_eq!(staged, b"");
}

#[test]
fn a_name_no_file_of_a_worktree_may_have_is_known() {
    for name in [
        "a",
        ".gitignore",
        "d/.gitx",
        "a..b/...",
        ".g\u{200b}it",
        "é",
    ] {
        assert!(save::plain(name.as_bytes()), "{name}");
    }
    for name in [
        "", "/a", "a/", "a//b", ".", "a/./b", "a/..", ".git", "a/.GiT/b",
    ] {
        assert!(!save::plain(name.as_bytes()), "{name}");
    }
    for ignored in ["\u{200c}", "\u{200f}", "\u{202a}", "\u{206f}", "\u{feff}"] {
        let name = format!("a/.g{ignored}it");
        assert!(!save::plain(name.as_bytes()), "{name:?}");
    }
}

#[test]
fn a_name_that_is_not_text_and_no_object_are_refused() {
    use std::os::unix::ffi::OsStrExt;
    let name = std::ffi::OsStr::from_bytes(b"w\xff");
    let err = text(Path::new(name)).unwrap_err();
    assert_eq!(err.to_string(), "The folder's name is not text");
    assert_eq!(text(Path::new("w")).unwrap(), "w");
    let err = save::id(b"warning: x\n").unwrap_err();
    assert_eq!(err.to_string(), "git named no object");
    let id = "a".repeat(40);
    assert_eq!(save::id(format!("{id}\n").as_bytes()).unwrap(), id);
}

#[test]
fn the_files_named_at_once_fit_a_command_line() {
    let sizes = |files: Vec<std::ffi::OsString>| {
        let groups = save::groups(&files);
        assert_eq!(groups.concat(), files);
        groups.iter().map(|group| group.len()).collect::<Vec<_>>()
    };
    assert_eq!(sizes(vec![]), [0; 0]);
    assert_eq!(sizes(vec!["a".into(); 1001]), [500, 500, 1]);
    assert_eq!(sizes(vec!["a".into(); 500]), [500]);
    assert_eq!(sizes(vec!["a".repeat(40 << 10).into(); 3]), [2, 1]);
}

#[test]
fn a_worktree_changed_meanwhile_stays_and_so_does_its_archive() {
    let s = setup();
    change(&s.path);
    let edit = |name: &str| std::fs::write(s.path.join(name), "more\n");
    let add = || {
        edit("staged later")?;
        run(&s.path, &["add", "staged later"]);
        Ok(())
    };
    let bisect = || {
        run(&s.path, &["bisect", "start"]);
        Ok(())
    };
    let scripts: [&dyn Fn() -> io::Result<()>; 4] =
        [&|| edit("edited"), &|| edit("brand new"), &add, &bisect];
    for (n, script) in scripts.into_iter().enumerate() {
        let token = s.token();
        let failed = (s.archives).archive(s.ask(&token), &script, &|| s.remove());
        let failed = failed.unwrap_err().to_string();
        assert!(failed.starts_with(MEANWHILE), "{failed}");
        assert!(
            failed.ends_with("are kept in Archived worktrees"),
            "{failed}"
        );
        assert!(s.path.exists());
        assert_eq!(s.left().len(), n + 1);
    }
    run(&s.path, &["bisect", "reset"]);
    // A script that cleans up is what it is for.
    let token = s.token();
    let clean = || std::fs::remove_file(s.path.join("own"));
    let archived = s.archives.archive(s.ask(&token), &clean, &|| s.remove());
    archived.unwrap();
    let id = s.archives.list().0[0].id;
    assert_eq!(id, 1004);
    s.restore(id).unwrap();
    assert!(s.path.join("own").exists());
}

#[test]
fn a_failed_script_or_removal_leaves_everything_as_it_was() {
    let s = setup();
    change(&s.path);
    let before = state(&s.path);
    let token = s.token();
    let no = || Err(io::Error::other("no"));
    let never = || panic!("removed without its script");
    let failed = s.archives.archive(s.ask(&token), &no, &never).unwrap_err();
    assert_eq!(failed.to_string(), "no");
    let failed = s.archives.archive(s.ask(&token), &|| Ok(()), &no);
    assert_eq!(failed.unwrap_err().to_string(), "no");
    assert_eq!(state(&s.path), before);
    assert_eq!(s.left(), [""; 0]);
    // One that stopped half way: what it took is in the archive.
    let half = || {
        std::fs::remove_file(s.path.join("own"))?;
        no()
    };
    let failed = s.archives.archive(s.ask(&token), &|| Ok(()), &half);
    let failed = failed.unwrap_err();
    assert_eq!(risk(&failed), None);
    let failed = failed.to_string();
    assert_eq!(
        failed,
        "no\nIts files as they were are kept in Archived worktrees"
    );
    let back = s.restore(1000).unwrap();
    assert_eq!(state(Path::new(&back.path)).0, before.0);
    // A script that failed after it changed a file: what the user may go past is still said.
    let token = s.token();
    let script = || {
        s.write("edited", "by the script");
        no().map_err(|err| risky(ArchiveRisk::Script, err))
    };
    let failed = (s.archives.archive(s.ask(&token), &script, &never)).unwrap_err();
    assert_eq!(risk(&failed), Some(ArchiveRisk::Script));
    assert!(failed.to_string().starts_with("no\nIts files"), "{failed}");
}

/// A git whose call number `n` fails, and how many it was asked.
fn failing(dir: &Path, n: u32) -> (fake::Fake, impl Fn() -> u32) {
    let count = dir.join("count");
    std::fs::write(&count, "0").unwrap();
    let at = count.display().to_string();
    // Every call names the folder it runs in once, first.
    let what = format!(
        "read -r n < '{at}'; n=$((n + 1)); echo $n > '{at}'; \
         if [ $n = {n} ]; then echo 'no git' >&2; exit 9; fi; break"
    );
    let asked = move || {
        let asked = std::fs::read_to_string(&count).unwrap();
        asked.trim().parse().unwrap()
    };
    (fake::before("-C", &what), asked)
}

/// A git whose call number `n` of those naming `word` fails, and how many there were.
fn failing_on(dir: &Path, word: &str, n: u32) -> (fake::Fake, impl Fn() -> u32) {
    let (fake, asked) = failing(dir, n);
    drop(fake);
    let at = dir.join("count").display().to_string();
    let what = format!(
        "read -r n < '{at}'; n=$((n + 1)); echo $n > '{at}'; \
         if [ $n = {n} ]; then echo 'no git' >&2; exit 9; fi; break"
    );
    (fake::before(word, &what), asked)
}

#[test]
fn whichever_step_of_an_archive_fails_nothing_is_lost() {
    let s = setup();
    change(&s.path);
    s.write("a.log", "x");
    let before = state(&s.path);
    let token = s.token();
    let tmp = tempfile::tempdir().unwrap();
    // Every call of each kind an archive makes, by a word only those have.
    let steps = [
        ("--unmerged", 2),
        ("symbolic-ref", 2),
        ("-A", 2),
        ("write-tree", 4),
        ("diff-tree", 5),
        ("hash-object", 2),
        ("commit-tree", 6),
        ("--batch-check", 1),
        ("ls-tree", 4),
        ("refs/worktree/", 2),
        ("create", 1),
        ("unbundle", 1),
        ("--verify-objects", 1),
        ("--stdin", 5),
        ("remove", 1),
    ];
    for (word, at_least) in steps {
        let mut reached = false;
        // Bounded: an archive makes fewer calls of a kind.
        for n in 1..40 {
            let (fake, asked) = failing_on(tmp.path(), word, n);
            let archived = (s.archives).archive(s.ask(&token), &|| Ok(()), &|| s.remove());
            let asked = asked();
            drop(fake);
            if archived.is_ok() {
                assert!(!s.path.exists());
                let id = s.archives.list().0[0].id;
                s.restore(id).unwrap();
                s.archives.delete(id).unwrap();
                s.write("a.log", "x");
            }
            assert_eq!(state(&s.path), before, "{word} {n}");
            // The worktree is whole: nothing is kept, or an archive the message tells of.
            let told = archived.as_ref().err().map(io::Error::to_string);
            let kept = told.is_some_and(|told| told.contains("kept in Archived worktrees"));
            assert_eq!(s.left().len(), usize::from(kept), "{word} {n}");
            for archive in s.archives.list().0 {
                s.archives.delete(archive.id).unwrap();
            }
            assert_eq!(s.held(), [""; 0], "{word} {n}");
            if asked < n {
                // Past the last one, none failed.
                archived.unwrap();
                assert!(asked >= at_least, "{word}: {asked}");
                reached = true;
                break;
            }
        }
        assert!(reached, "{word}");
    }
}

#[test]
fn whichever_step_of_a_restore_fails_leaves_nothing_behind() {
    let s = setup();
    change(&s.path);
    let before = state(&s.path);
    let id = s.archive().unwrap();
    run(&s.root, &["branch", "-D", "worktree-w"]);
    let refs = || git::output(&s.root, &["for-each-ref"], &[0]).unwrap();
    let (none, tmp) = (refs(), tempfile::tempdir().unwrap());
    let to = (s.path.to_str().unwrap(), Some("worktree-w"));
    let (mut failures, mut reached) = (0, false);
    // Every call; bounded: a restore makes fewer.
    for n in 1..200 {
        let (fake, asked) = failing(tmp.path(), n);
        let restored = s.archives.restore(id, &s.root, to, 2000);
        let asked = asked();
        drop(fake);
        assert_eq!(s.left(), ["1000"], "call {n}");
        if restored.is_ok() {
            assert_eq!(state(&s.path), before, "call {n}");
            if asked < n {
                reached = true;
                break;
            }
            s.remove().unwrap();
            run(&s.root, &["branch", "-D", "worktree-w"]);
            continue;
        }
        failures += 1;
        assert!(!s.path.exists(), "call {n}");
        assert_eq!(refs(), none, "call {n}");
    }
    assert!(reached && failures > 10, "{failures}");
}

#[test]
fn a_damaged_archive_is_neither_made_nor_restored() {
    let s = setup();
    change(&s.path);
    let token = s.token();
    let before = state(&s.path);
    {
        // Git says it wrote the bundle, and it is cut short.
        let _fake = fake::before("unbundle", "for f; do :; done; : > \"$f\"");
        let failed = s
            .archives
            .archive(s.ask(&token), &|| Ok(()), &|| s.remove());
        failed.unwrap_err();
    }
    assert_eq!(state(&s.path), before);
    assert_eq!(s.left(), [""; 0]);
    let id = s.archive().unwrap();
    let bundle = s.archives.dir(id).join(BUNDLE);
    let whole = std::fs::read(&bundle).unwrap();
    std::fs::write(&bundle, &whole[..whole.len() - 30]).unwrap();
    s.restore(id).unwrap_err();
    assert!(!s.path.exists());
    std::fs::write(&bundle, whole).unwrap();
    s.restore(id).unwrap();
    assert_eq!(state(&s.path), before);
}

#[test]
fn a_bundle_git_takes_that_lacks_a_file_is_not_an_archive() {
    let s = setup();
    s.write("new", "only here");
    let before = state(&s.path);
    let token = s.token();
    // What the archive will hold, and the same bundle but for the blob of `new`.
    let scratch = s.archives.scratch(&s.path).unwrap();
    let saved = scratch.save(&s.path).unwrap();
    let bare = scratch.dir.join("git/store.git");
    let tmp = tempfile::tempdir().unwrap();
    let main = s.branch("main").unwrap();
    let list = ["rev-list", "--objects", &saved.files, &format!("^{main}")];
    let objects = String::from_utf8(git::output(&bare, &list, &[0]).unwrap()).unwrap();
    let kept = objects.lines().filter(|line| !line.ends_with(" new"));
    let ids: String = kept.map(|line| format!("{}\n", &line[..40])).collect();
    assert_eq!(ids.lines().count() + 1, objects.lines().count());
    let args = ["pack-objects", "--stdout", "-q"].map(std::ffi::OsStr::new);
    let pack = git::run(&bare, &args, ids.as_bytes(), &[0], 1 << 20).unwrap();
    let (files, staged) = (&saved.files, &saved.staged);
    let head = format!(
        "# v2 git bundle\n-{main} first\n{files} refs/hive/files\n{staged} refs/hive/staged\n\n"
    );
    let bundle = tmp.path().join("bundle");
    std::fs::write(&bundle, [head.as_bytes(), &pack].concat()).unwrap();
    drop(scratch);
    let failed = {
        let what = format!("for f; do :; done; cp '{}' \"$f\"", bundle.display());
        let _fake = fake::before("unbundle", &what);
        s.archives
            .archive(s.ask(&token), &|| Ok(()), &|| s.remove())
    };
    let failed = failed.unwrap_err().to_string();
    // Taken, and read back.
    assert!(
        failed.starts_with("Hive could not read the archive whole: ")
            && failed.contains("rev-list"),
        "{failed}"
    );
    assert_eq!(state(&s.path), before);
    assert_eq!(s.left(), [""; 0]);
}

#[test]
fn it_survives_its_projects_history_rewritten_until_its_ref_goes_too() {
    let s = setup();
    change(&s.path);
    let before = state(&s.path);
    let id = s.archive().unwrap();
    let old = s.branch("main").unwrap();
    let forget = || {
        run(&s.root, &["reflog", "expire", "--expire=now", "--all"]);
        run(&s.root, &["gc", "-q", "--prune=now"]);
    };
    run(&s.root, &["checkout", "-q", "--orphan", "rewritten"]);
    run(&s.root, &["commit", "-q", "-m", "all again"]);
    run(&s.root, &["branch", "-M", "main"]);
    run(&s.root, &["branch", "-D", "worktree-w"]);
    forget();
    s.restore(id).unwrap();
    assert_eq!(state(&s.path), before);
    // Without it the archive cannot come back, and says so.
    s.remove().unwrap();
    run(&s.root, &["branch", "-D", "worktree-w"]);
    let held = format!("refs/hive/archives/{id}/0");
    run(&s.root, &["update-ref", "-d", &held]);
    forget();
    assert_eq!(worktree::commit_of(&s.root, &old), None);
    let lost = "The project no longer has the commits this archive builds on";
    assert_eq!(s.restore(id).unwrap_err().to_string(), lost);
    // Deleted all the same, also once the project is gone.
    s.archives.delete(id).unwrap();
}

#[test]
fn the_refs_of_an_archive_go_with_it_whatever_deletes_it() {
    let s = setup();
    let first = s.archive().unwrap();
    s.restore(first).unwrap();
    s.archive().unwrap();
    assert_eq!(s.held().len(), 2);
    // Half deleted when the service stopped.
    let gone = s.archives.root.join(format!("{GONE}{first}"));
    std::fs::rename(s.archives.dir(first), gone).unwrap();
    s.archives.sweep();
    assert_eq!(s.held().len(), 1);
    // A repository git cannot write in keeps it, and the archive goes.
    let lock = s.root.join(".git/packed-refs.lock");
    std::fs::write(&lock, "").unwrap();
    s.archives.release_all();
    std::fs::remove_file(&lock).unwrap();
    s.archives.release_all();
    assert_eq!(s.held(), [""; 0]);
}

#[test]
fn a_project_without_the_commits_it_builds_on_says_so() {
    let s = setup();
    let id = s.archive().unwrap();
    let other = s.root.parent().unwrap().join("other");
    std::fs::create_dir(&other).unwrap();
    run(&other, &["init", "-q", "-b", "main"]);
    commit(&other, "o");
    let refused = s.archives.plan(id, &other).unwrap_err().to_string();
    let why = "The project no longer has the commits this archive builds on";
    assert_eq!(refused, why);
}

#[test]
fn what_cannot_be_read_is_said_and_the_rest_listed() {
    let s = setup();
    assert_eq!(s.archives.list(), (vec![], None));
    let id = s.archive().unwrap();
    let broken = s.archives.dir(7);
    std::fs::create_dir(&broken).unwrap();
    let (listed, error) = s.archives.list();
    assert_eq!(listed.len(), 1);
    let error = error.unwrap();
    assert!(error.starts_with(&broken.display().to_string()), "{error}");
    let mut record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(s.archives.dir(id).join(RECORD)).unwrap()).unwrap();
    record["head"] = "--upload-pack=x".into();
    std::fs::write(broken.join(RECORD), record.to_string()).unwrap();
    let error = s.archives.list().1.unwrap();
    assert!(error.ends_with("its record names no commit"), "{error}");
    assert_eq!(s.archives.project(id).unwrap(), s.root.to_str().unwrap());
    // A file where its folder should be: said as it is, not as one deleted.
    std::fs::remove_dir_all(&broken).unwrap();
    std::fs::write(&broken, "").unwrap();
    let error = s.archives.list().1.unwrap();
    assert!(!error.contains("no longer there"), "{error}");

    let file = s.root.join("file");
    std::fs::write(&file, "").unwrap();
    let (listed, error) = Archives::new(file).list();
    assert_eq!(listed, []);
    assert!(error.is_some());
}

#[test]
fn there_are_so_many_at_most() {
    let s = setup();
    for id in 0..MOST {
        std::fs::create_dir_all(s.archives.dir(1000 + id as u64)).unwrap();
    }
    let refused = s.archives.archive(s.ask("t"), &|| Ok(()), &|| s.remove());
    let refused = refused.unwrap_err().to_string();
    assert_eq!(
        refused,
        "Hive keeps at most 500 archived worktrees: delete some first"
    );
    assert!(s.path.exists());
    assert_eq!(s.archives.free(1000), 1500);
    assert_eq!(s.archives.free(3), 3);
}

#[test]
fn what_a_stopped_service_left_goes_and_an_uninstall_ends_it_all() {
    let s = setup();
    // No folder yet.
    s.archives.sweep();
    let id = s.archive().unwrap();
    for name in [".new-3", ".gone-4", "mine"] {
        std::fs::create_dir_all(s.archives.root.join(name).join("in")).unwrap();
    }
    s.archives.sweep();
    let mut left = s.left();
    left.sort();
    assert_eq!(left, ["1000", "mine"]);
    s.archives.leave();
    let gone = "Hive is being uninstalled";
    let refused = s.archives.plan(id, &s.root).unwrap_err();
    assert_eq!(refused.to_string(), gone);
    assert_eq!(s.archives.delete(id).unwrap_err().to_string(), gone);
}

#[test]
fn a_restore_whose_date_cannot_be_written_is_one_all_the_same() {
    let s = setup();
    let id = s.archive().unwrap();
    let dir = s.archives.dir(id);
    let mode = |mode| std::fs::set_permissions(&dir, PermissionsExt::from_mode(mode)).unwrap();
    mode(0o500);
    let restored = s.restore(id);
    mode(0o700);
    restored.unwrap();
    assert!(s.path.exists());
    assert_eq!(s.archives.list().0[0].restored_ms, None);
}

/// The worktree of a clone of `s`'s project that downloads a file only when it needs it.
fn partial(s: Setup, more: &[&str], start: &str) -> Setup {
    for allow in ["uploadpack.allowFilter", "uploadpack.allowAnySHA1InWant"] {
        run(&s.root, &["config", allow, "true"]);
    }
    let root = s.root.with_file_name("partial");
    let from = format!("file://{}", s.root.display());
    let to = [from.as_str(), root.to_str().unwrap()];
    let clone = ["clone", "-q", "--filter=blob:none"];
    run(&s.root, &[&clone[..], more, &to].concat());
    let path = root.join("w");
    let at = path.to_str().unwrap();
    run(&root, &["worktree", "add", "-q", "-b", "w", at, start]);
    Setup { root, path, ..s }
}

#[test]
fn a_file_git_never_downloaded_stops_the_archive_until_it_is() {
    let s = partial(setup(), &["--sparse"], "HEAD");
    run(&s.path, &["sparse-checkout", "set", "--no-cone", "/edited"]);
    s.write("edited", "precious\n");
    let refused = s.archives.look(&s.root, &s.path).unwrap_err().to_string();
    let why = "was never downloaded (a partial clone), so an archive could not bring it back";
    assert!(refused.contains(why), "{refused}");
    // As the message says.
    run(&s.path, &["sparse-checkout", "disable"]);
    let before = state(&s.path);
    let id = s.archive().unwrap();
    s.restore(id).unwrap();
    assert_eq!(state(&s.path), before);
}

#[test]
fn an_ordinary_partial_clone_is_archived_and_one_without_its_branchs_history_is_not() {
    let s = setup();
    std::fs::write(s.root.join("edited"), "second\n").unwrap();
    run(&s.root, &["commit", "-q", "-a", "-m", "second"]);
    // A branch of someone else, whose first version of the file only the remote has.
    run(&s.root, &["checkout", "-q", "-b", "theirs"]);
    for text in ["one\n", "two\n"] {
        std::fs::write(s.root.join("edited"), text).unwrap();
        run(&s.root, &["commit", "-q", "-a", "-m", text]);
    }
    run(&s.root, &["checkout", "-q", "main"]);
    let s = partial(s, &[], "HEAD~1");
    commit(&s.path, "own");
    change(&s.path);
    let before = state(&s.path);
    let id = s.archive().unwrap();
    s.restore(id).unwrap();
    assert_eq!(state(&s.path), before);

    let path = s.root.join("theirs");
    let at = path.to_str().unwrap();
    run(
        &s.root,
        &["worktree", "add", "-q", "--detach", at, "origin/theirs"],
    );
    let s = Setup { path, ..s };
    let refused = s.archive().unwrap_err().to_string();
    let why = "Git never downloaded some older files of this branch (a partial clone)";
    assert!(refused.starts_with(why), "{refused}");
    assert!(s.path.exists());
}

#[test]
fn a_restore_runs_no_program_of_the_repositorys_configuration() {
    let s = setup();
    let id = s.archive().unwrap();
    let ran = s.root.with_file_name("ran");
    let config = |key: &str, value: &str| run(&s.root, &["config", key, value]);
    let gone = || {
        assert!(!ran.exists());
        s.remove().unwrap();
        run(&s.root, &["branch", "-D", "worktree-w"]);
        let _ = std::fs::remove_file(&ran);
    };
    // Its hooks: one runs for each ref made, whatever is checked out; one that fails too.
    let hook = s.root.join(".git/hooks/reference-transaction");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    let script = format!("#!/bin/sh\ntouch '{}'\n", ran.display());
    crate::program::write_program(&hook, &script);
    let _ = std::fs::remove_file(&ran);
    run_quiet(&s.root, &["branch", "-D", "worktree-w"], &ran);
    s.restore(id).unwrap();
    assert!(!ran.exists());
    // And as a restore that fails is undone.
    run(
        &s.root,
        &["worktree", "remove", "--force", s.path.to_str().unwrap()],
    );
    run_quiet(&s.root, &["branch", "-D", "worktree-w"], &ran);
    {
        let _fake = fake::before("checkout-index", "exit 9");
        s.restore(id).unwrap_err();
    }
    assert!(!ran.exists() && !s.path.exists());
    std::fs::remove_file(&hook).unwrap();
    // What tells the refs of a repository it borrows objects from.
    let other = s.root.with_file_name("other");
    std::fs::create_dir(&other).unwrap();
    run(&other, &["init", "-q"]);
    commit(&other, "o");
    let objects = other.join(".git/objects").display().to_string();
    std::fs::write(s.root.join(".git/objects/info/alternates"), objects + "\n").unwrap();
    config(
        "core.alternateRefsCommand",
        &format!("touch '{}'; true", ran.display()),
    );
    s.restore(id).unwrap();
    gone();
    // A transport put in the place of every path.
    config("protocol.ext.allow", "always");
    let ext = format!("url.ext::touch {} .insteadOf", ran.display());
    config(&ext, "/");
    s.restore(id).unwrap_err();
    assert!(!ran.exists() && !s.path.exists());
}

/// Runs git, whose hook leaves `ran`, and removes that.
fn run_quiet(at: &Path, args: &[&str], ran: &Path) {
    run(at, args);
    std::fs::remove_file(ran).unwrap();
}

#[test]
fn a_ref_of_the_users_is_never_reached_through_hives() {
    let s = setup();
    run(&s.root, &["branch", "theirs"]);
    let theirs = s.branch("theirs");
    let point = |id: u64| {
        let name = format!("refs/hive/archives/{id}/0");
        run(&s.root, &["symbolic-ref", &name, "refs/heads/theirs"]);
    };
    commit(&s.root, "main moves on");
    point(1000);
    let id = s.archive().unwrap();
    assert_eq!((id, s.branch("theirs")), (1000, theirs.clone()));
    point(1000);
    s.archives.delete(id).unwrap();
    assert_eq!((s.branch("theirs"), s.held()), (theirs, vec![]));
}

#[test]
fn a_deleted_file_does_not_come_back_as_the_projects_own() {
    let s = setup();
    let names = "x.env\ny.env\nz/z.env\n";
    std::fs::write(s.root.join(".git/info/exclude"), names).unwrap();
    std::fs::write(s.root.join(".worktreeinclude"), names).unwrap();
    std::fs::create_dir(s.root.join("z")).unwrap();
    for name in names.lines() {
        std::fs::write(s.root.join(name), "of main").unwrap();
        std::fs::create_dir_all(s.path.join("z")).unwrap();
        s.write(name, "of the branch");
        run(&s.path, &["add", "-f", name]);
    }
    run(&s.path, &["commit", "-q", "-m", "env"]);
    // One not staged as deleted, one staged so, and one with its folder.
    std::fs::remove_file(s.path.join("x.env")).unwrap();
    run(&s.path, &["rm", "-q", "y.env"]);
    std::fs::remove_dir_all(s.path.join("z")).unwrap();
    let before = state(&s.path);
    let id = s.archive().unwrap();
    s.restore(id).unwrap();
    assert_eq!(state(&s.path), before);
    assert!(!s.path.join("z").exists());
}

#[test]
fn a_link_put_there_right_before_git_runs_is_refused_too() {
    let s = setup();
    std::fs::write(s.root.join(".worktreeinclude"), "none\n").unwrap();
    let id = s.archive().unwrap();
    let to = (s.path.to_str().unwrap(), Some("worktree-w"));
    let (folder, elsewhere) = (s.path.parent().unwrap(), s.root.with_file_name("elsewhere"));
    std::fs::create_dir(&elsewhere).unwrap();
    let (at, link) = (folder.display(), elsewhere.display());
    let _fake = fake::before(
        "check-ignore",
        &format!("rmdir '{at}'; ln -s '{link}' '{at}'"),
    );
    let refused = s.archives.restore(id, &s.root, to, 2000).unwrap_err();
    assert!(
        refused.to_string().contains(" is a link, or no folder"),
        "{refused}"
    );
    assert!(folder.is_symlink());
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
}

#[test]
fn a_submodules_link_is_read_through_no_other_and_no_longer_than_a_path() {
    let s = setup();
    s.submodule();
    let modules = s.git_dir().join("modules");
    let lost = [left_out::Lost {
        name: b"sub/".to_vec(),
        why: NESTED,
    }];
    let named = || {
        let mut walk = left_out::Walk::new(Bounds::default());
        let found = left_out::modules(&s.path, &modules, &lost, &mut walk).unwrap();
        found
            .iter()
            .map(|lost| lost.name.clone())
            .collect::<Vec<_>>()
    };
    let none: [Vec<u8>; 0] = [];
    assert_eq!(named(), none);
    // Whatever takes its place once git has read it: its repository is then named as well.
    let (link, kept) = (s.path.join("sub/.git"), s.path.join("kept.git"));
    let text = std::fs::read_to_string(&link).unwrap();
    std::fs::rename(&link, &kept).unwrap();
    symlink(&kept, &link).unwrap();
    assert_eq!(named(), [b"sub/"]);
    std::fs::remove_file(&link).unwrap();
    // It would name the same folder, had it been read.
    std::fs::write(&link, text + &"\n".repeat(8 << 10)).unwrap();
    assert_eq!(named(), [b"sub/"]);
    std::fs::remove_file(&link).unwrap();
    nix::unistd::mkfifo(&link, nix::sys::stat::Mode::S_IRWXU).unwrap();
    assert_eq!(named(), [b"sub/"]);
}

#[test]
fn a_worktree_past_what_is_looked_at_is_refused() {
    use std::time::Duration;
    let s = setup();
    s.submodule();
    for folder in ["empty/a/b/c", "ignored/a"] {
        std::fs::create_dir_all(s.path.join(folder)).unwrap();
    }
    s.write("ignored/a/x", "");
    std::fs::rename(s.path.join("kept"), s.path.join("Kept")).unwrap();
    let scratch = s.archives.scratch(&s.path).unwrap();
    let saved = scratch.save(&s.path).unwrap();
    let tree = scratch.tree(&saved.files).unwrap();
    let modules = s.git_dir().join("modules");
    let look = |entries: u64, time: Duration| {
        let mut walk = left_out::Walk::new(Bounds { entries, time });
        let mut lost = tree.left_out(&s.path, &mut walk)?;
        lost.extend(left_out::modules(&s.path, &modules, &[], &mut walk)?);
        Ok::<_, io::Error>(lost)
    };
    let minute = Duration::from_secs(60);
    let whole = look(1000, minute).unwrap();
    assert!(whole.iter().any(|lost| lost.name == b"ignored/"));
    // At whichever file it ends, it is refused and names nothing.
    let enough = (0..1000).find(|&entries| match look(entries, minute) {
        Ok(lost) => lost == whole,
        Err(err) => {
            let err = err.to_string();
            assert!(
                err.starts_with("This worktree has more files than"),
                "{err}"
            );
            false
        }
    });
    assert!(enough.unwrap() > 20, "{enough:?}");
    look(1000, Duration::ZERO).unwrap_err();
}

#[test]
fn an_archive_deleted_without_its_project_says_what_stays() {
    let s = setup();
    let id = s.archive().unwrap();
    let moved = s.root.with_file_name("moved");
    std::fs::rename(&s.root, &moved).unwrap();
    let said = s.archives.delete(id).unwrap().unwrap();
    let refs = format!("refs/hive/archives/{id}/");
    assert!(
        said.contains(" is no longer there. If the project was moved"),
        "{said}"
    );
    assert!(said.contains(&refs), "{said}");
    assert_eq!(s.archives.list(), (vec![], None));
    // Nothing to say when all of it went, or when there is none.
    std::fs::rename(&moved, &s.root).unwrap();
    assert_eq!(s.archives.delete(id).unwrap(), None);
}

/// A commit on `parent` whose tree is its own with a file named `name` more, whatever that name
/// is: git itself makes none like these, and checks none out.
fn crafted(root: &Path, parent: &str, name: &str) -> String {
    let listing = git::output(root, &["ls-tree", "-z", parent], &[0]).unwrap();
    let listing = String::from_utf8(listing).unwrap();
    let blob = listing
        .split('\0')
        .find(|line| line.contains(" blob "))
        .unwrap();
    let blob = &blob.split('\t').next().unwrap()[blob.find(" blob ").unwrap() + 6..];
    let mine = format!("100644 blob {blob}\t{name}");
    let lines = listing.split('\0').filter(|line| !line.is_empty());
    let mut entries: Vec<(Vec<u8>, Vec<u8>)> = lines
        .chain([mine.as_str()])
        .map(|line| {
            let (what, name) = line.split_once('\t').unwrap();
            let [mode, kind, id] = what.split(' ').collect::<Vec<_>>()[..] else {
                panic!("{line}");
            };
            let mode = mode.trim_start_matches('0');
            let bytes = (0..id.len()).step_by(2);
            let id = bytes.map(|at| u8::from_str_radix(&id[at..at + 2], 16).unwrap());
            let entry = [format!("{mode} {name}\0").into_bytes(), id.collect()].concat();
            let end = if kind == "tree" { "/" } else { "" };
            (format!("{name}{end}").into_bytes(), entry)
        })
        .collect();
    entries.sort();
    let tree: Vec<u8> = entries.into_iter().flat_map(|(_, entry)| entry).collect();
    let write = ["hash-object", "-t", "tree", "-w", "--stdin", "--literally"];
    let tree = git::run(root, &write.map(OsStr::new), &tree, &[0], 1 << 10).unwrap();
    committed(root, &save::id(&tree).unwrap(), &[parent])
}

/// A commit of `tree` on `parents`.
fn committed(root: &Path, tree: &str, parents: &[&str]) -> String {
    let who = ["-c", "user.name=x", "-c", "user.email=x@x"];
    let parents = parents.iter().flat_map(|parent| ["-p", *parent]);
    let args = who.into_iter().chain(["commit-tree", "-m", "crafted"]);
    let args: Vec<&str> = args.chain(parents).chain([tree]).collect();
    save::id(&git::output(root, &args, &[0]).unwrap()).unwrap()
}

/// Names no worktree may have a file by, the first two leading to `victim`.
fn outside(victim: &Path) -> [String; 6] {
    [
        "../../../../victim".to_owned(),
        victim.to_str().unwrap().to_owned(),
        ".git".to_owned(),
        ".GIT".to_owned(),
        "d/.git/hooks/x".to_owned(),
        ".g\u{200c}it".to_owned(),
    ]
}

#[test]
fn an_archive_whose_commit_names_files_elsewhere_restores_nothing_and_touches_nothing() {
    let s = setup();
    let victim = s.root.with_file_name("victim");
    std::fs::write(&victim, "stays").unwrap();
    let id = s.archive().unwrap();
    let dir = s.archives.dir(id);
    let bundle = dir.join(BUNDLE);
    let at = bundle.to_str().unwrap();
    let fetched = [
        "refs/hive/files:refs/t/files",
        "refs/hive/staged:refs/t/staged",
    ];
    run(&s.root, &[&["fetch", "-q", at][..], &fetched].concat());
    run(&s.root, &["branch", "-D", "worktree-w"]);
    let record = std::fs::read(dir.join(RECORD)).unwrap();
    let index = || std::fs::read(s.root.join(".git/index")).unwrap();
    let before = index();
    for name in outside(&victim) {
        // The same archive, its commit replaced under what was staged and the files.
        let mut record: serde_json::Value = serde_json::from_slice(&record).unwrap();
        let head = crafted(&s.root, record["head"].as_str().unwrap(), &name);
        let staged = committed(&s.root, "refs/t/staged^{tree}", &[&head]);
        let files = [&head, &staged, "refs/t/files^3"];
        let files = committed(&s.root, "refs/t/files^{tree}", &files);
        for (to, commit) in [("files", &files), ("staged", &staged)] {
            run(&s.root, &["update-ref", &format!("refs/hive/{to}"), commit]);
        }
        std::fs::remove_file(&bundle).unwrap();
        let refs = ["refs/hive/files", "refs/hive/staged", "^main"];
        run(
            &s.root,
            &[&["bundle", "create", "-q", at][..], &refs].concat(),
        );
        record["head"] = head.into();
        record["files"] = files.into();
        record["staged"] = staged.into();
        std::fs::write(dir.join(RECORD), record.to_string()).unwrap();
        let refused = s.restore(id).map(|_| ()).map_err(|err| err.to_string());
        assert_eq!(std::fs::read(&victim).unwrap(), b"stays", "{name}");
        assert!(index() == before, "{name}");
        let refused = refused.unwrap_err();
        let why = " is no name a file of a worktree may have";
        assert!(refused.contains(why), "{name}: {refused}");
        assert!(
            !s.path.exists() && s.branch("worktree-w").is_none(),
            "{name}"
        );
    }
}

#[test]
fn a_worktree_whose_commit_names_files_elsewhere_is_not_archived() {
    let s = setup();
    let victim = s.root.with_file_name("victim");
    let head = s.branch("worktree-w").unwrap();
    for name in outside(&victim) {
        let made = crafted(&s.root, &head, &name);
        run(&s.path, &["update-ref", "refs/heads/worktree-w", &made]);
        let refused = s.archives.look(&s.root, &s.path).unwrap_err().to_string();
        let why = " is no name a file of a worktree may have";
        assert!(refused.contains(why), "{name}: {refused}");
    }
}

use std::collections::BTreeMap;
use std::os::unix::fs::{PermissionsExt, symlink};

use super::*;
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

    let back = s.restore(1000).unwrap();
    let expected = Back {
        path: s.path.to_str().unwrap().into(),
        branch: Some("worktree-w".into()),
        resume: Some("s-1".into()),
        notes: vec![],
    };
    assert_eq!(back, expected);
    assert_eq!(state(&s.path), before);
    // No ref of the user's was made, and the archive stays.
    assert_eq!(git::output(&s.root, &["for-each-ref"], &[0]).unwrap(), refs);
    let restored = s.archives.list().0.remove(0);
    assert_eq!(restored.restored_ms, Some(2000));

    s.archives.delete(1000).unwrap();
    assert_eq!(s.left(), [""; 0]);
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
    let nested_why = "a repository of its own: only which commit it is on is kept";
    assert_eq!(
        named,
        [
            kept(
                ".hive-restore-7.tmp",
                "a restore left it beside another file"
            ),
            kept("a.log", ignored),
            kept("ignored/", ignored),
            kept("nested", nested_why),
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
    let told = look.map(|look| look.not_kept.iter().any(|kept| kept.why == UNREAD));
    let elsewhere = |err: io::Error| err.to_string() == ELSEWHERE;
    assert!(told.unwrap_or_else(elsewhere));
    // Only the first ones are named.
    for n in 0..200 {
        std::fs::write(s.path.join(format!("{n}.log")), "x").unwrap();
    }
    let look = s.archives.look(&s.root, &s.path).unwrap();
    assert_eq!((look.not_kept.len(), look.more), (200, 5));
}

const UNREAD: &str = "Hive cannot read it";
const ELSEWHERE: &str = "Hive could not look into every folder of this worktree";

#[test]
fn a_submodule_not_checked_out_has_nothing_to_lose() {
    let s = setup();
    let sub = s.root.parent().unwrap().join("sub");
    std::fs::create_dir(&sub).unwrap();
    run(&sub, &["init", "-q"]);
    commit(&sub, "s");
    let from = sub.to_str().unwrap();
    let allow = "protocol.file.allow=always";
    run(
        &s.path,
        &["-c", allow, "submodule", "add", "-q", from, "sub"],
    );
    run(&s.path, &["commit", "-q", "-m", "sub"]);
    let look = s.archives.look(&s.root, &s.path).unwrap();
    assert_eq!(look.not_kept.len(), 1);
    assert_eq!(look.not_kept[0].path, "sub");
    run(&s.path, &["submodule", "deinit", "-q", "-f", "sub"]);
    let look = s.archives.look(&s.root, &s.path).unwrap();
    assert_eq!(look.not_kept, []);
    let id = s.archive().unwrap();
    s.restore(id).unwrap();
    assert!(s.path.join("sub").is_dir());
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
    // The untouched one is as git has it, for the user's filter to make again; the other is not.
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
    assert_eq!(blob("c.up"), b"LOUD\n");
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
fn a_file_is_deleted_with_the_folders_it_leaves_empty_and_never_through_a_link() {
    let tmp = tempfile::tempdir().unwrap();
    let at = tmp.path().join("w");
    std::fs::create_dir_all(at.join("a/b/c")).unwrap();
    for name in ["a/b/c/x", "a/y", "z"] {
        std::fs::write(at.join(name), "").unwrap();
    }
    symlink("a", at.join("link")).unwrap();
    let drop = |name: &str| save::drop_file(&at, Path::new(name)).unwrap();
    drop("a/b/c/x");
    assert!(!at.join("a/b").exists() && at.join("a/y").exists());
    drop("link/y");
    assert!(at.join("a/y").exists());
    drop("a/none");
    drop("z");
    assert!(!at.join("z").exists());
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
    let failed = failed.unwrap_err().to_string();
    assert_eq!(
        failed,
        "no\nIts files as they were are kept in Archived worktrees"
    );
    let back = s.restore(1000).unwrap();
    assert_eq!(state(Path::new(&back.path)).0, before.0);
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

/// Every how many git calls one fails below: with each it takes minutes.
const STRIDE: usize = 4;

#[test]
fn whichever_step_of_an_archive_fails_nothing_is_lost() {
    let s = setup();
    change(&s.path);
    std::fs::write(s.path.join("a.log"), "x").unwrap();
    let before = state(&s.path);
    let token = s.token();
    let tmp = tempfile::tempdir().unwrap();
    let mut failures = 0;
    for n in (1..200).step_by(STRIDE) {
        let (fake, asked) = failing(tmp.path(), n);
        let archived = s
            .archives
            .archive(s.ask(&token), &|| Ok(()), &|| s.remove());
        let asked = asked();
        drop(fake);
        if archived.is_ok() {
            // Past its last call, or one it does without.
            assert!(!s.path.exists());
            let id = s.archives.list().0[0].id;
            s.restore(id).unwrap();
            s.archives.delete(id).unwrap();
            std::fs::write(s.path.join("a.log"), "x").unwrap();
            if asked < n {
                break;
            }
        }
        failures += u32::from(archived.is_err());
        assert_eq!(state(&s.path), before, "call {n}");
        // The worktree is whole: nothing is kept, or an archive the message tells of.
        let told = archived.err().map(|err| err.to_string());
        let kept = told.is_some_and(|told| told.contains("kept in Archived worktrees"));
        assert_eq!(s.left().len(), usize::from(kept), "call {n}");
        for archive in s.archives.list().0 {
            s.archives.delete(archive.id).unwrap();
        }
    }
    assert!(failures > 10, "{failures}");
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
    let mut failures = 0;
    for n in (1..200).step_by(STRIDE) {
        let (fake, asked) = failing(tmp.path(), n);
        let restored = s.archives.restore(id, &s.root, to, 2000);
        let asked = asked();
        drop(fake);
        assert_eq!(s.left(), ["1000"], "call {n}");
        if restored.is_ok() {
            assert_eq!(state(&s.path), before, "call {n}");
            if asked < n {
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
    assert!(failures > 3, "{failures}");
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
fn a_project_without_the_commits_it_builds_on_says_so() {
    let s = setup();
    let id = s.archive().unwrap();
    let other = s.root.parent().unwrap().join("other");
    std::fs::create_dir(&other).unwrap();
    run(&other, &["init", "-q", "-b", "main"]);
    commit(&other, "o");
    let refused = s.archives.plan(id, &other).unwrap_err().to_string();
    let why = "The project no longer has the commits this archive builds on";
    assert!(refused.starts_with(why), "{refused}");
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

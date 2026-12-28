//! The radar over real repositories, on Unix: no work is added for Windows (D17.0), where git's
//! fake, its odd file names and its `file://` clones are not.

use super::*;
use crate::git::fake::{self, Act};
use crate::health::tests::{commit, run, worktree};
use std::cell::Cell;
use std::time::SystemTime;

/// A repository at `<top>/repo` on `main`, its linked worktrees beside it, and a radar whose
/// folder is `<top>/hive/radar`.
struct World {
    _tmp: tempfile::TempDir,
    top: PathBuf,
    project: Project,
    radar: Radar,
    /// The time told to the radar: each run is a day later, long past any rest.
    now: Cell<Instant>,
}

/// Ten lines, so edits far apart merge.
const TEXT: &str = "0\n1\n2\n3\n4\n5\n6\n7\n8\n9\n";

/// [`TEXT`] with its line `line` replaced.
fn edited(line: usize, by: &str) -> String {
    let lines = TEXT.lines().enumerate();
    lines
        .map(|(i, old)| if i == line { by } else { old })
        .map(|line| format!("{line}\n"))
        .collect()
}

impl World {
    fn new(worktrees: &[&str]) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let top = crate::paths::canonical(tmp.path()).unwrap();
        let root = top.join("repo");
        std::fs::create_dir(&root).unwrap();
        run(&root, &["init", "-q", "-b", "main"]);
        std::fs::write(root.join("a"), TEXT).unwrap();
        std::fs::write(root.join("b"), TEXT).unwrap();
        std::fs::write(root.join(".gitignore"), "*.log\n").unwrap();
        run(&root, &["add", "-A"]);
        run(&root, &["commit", "-q", "-m", "first"]);
        let project = Project {
            id: root.display().to_string(),
            name: "repo".into(),
            path: root.display().to_string(),
            worktrees: vec![worktree(&root, Some("main"), true)],
            error: None,
            group: false,
            folder: false,
            parent: None,
            jj: false,
            trunk: None,
        };
        let radar = Radar::new(top.join("hive/radar"));
        let mut world = Self {
            _tmp: tmp,
            top,
            project,
            radar,
            now: Cell::new(Instant::now()),
        };
        worktrees.iter().for_each(|name| world.add(name));
        world
    }

    fn at(&self, name: &str) -> PathBuf {
        self.top.join(name)
    }

    fn add(&mut self, name: &str) {
        let dir = self.at(name);
        let path = dir.to_str().unwrap();
        run(
            &self.at("repo"),
            &["worktree", "add", "-q", "-b", name, path],
        );
        self.list(name, Some(name));
    }

    /// Lists the worktree at `<top>/<name>` in the project.
    fn list(&mut self, name: &str, branch: Option<&str>) {
        let mut w = worktree(&self.at(name), branch, false);
        w.name = name.into();
        self.project.worktrees.push(w);
    }

    fn write(&self, worktree: &str, file: &str, content: &str) {
        let path = self.at(worktree).join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, content).unwrap();
        // Written well before any read: one written while it is read is read again.
        let old = SystemTime::now() - Duration::from_secs(3600 - content.len() as u64 % 3600);
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(old).unwrap();
    }

    fn commit(&self, worktree: &str) {
        let dir = self.at(worktree);
        run(&dir, &["add", "-A"]);
        run(&dir, &["commit", "-q", "--allow-empty", "-m", "c"]);
    }

    /// The worktree changed, as the health check would tell.
    fn changed(&self, worktree: &str) {
        self.radar.touched(&self.at(worktree).display().to_string());
    }

    fn at_once(&self) -> Ran {
        let projects = std::slice::from_ref(&self.project);
        self.radar.run(projects, self.now.get())
    }

    fn run(&self) -> Vec<(String, Vec<WorktreeConflicts>)> {
        self.now.set(self.now.get() + Duration::from_secs(86_400));
        self.at_once().news
    }

    /// Whether another run is to follow by itself.
    fn unfinished(&self) -> bool {
        self.kept(|kept| kept.wants())
    }

    fn path(&self, name: &str) -> String {
        self.at(name).display().to_string()
    }

    /// The store's objects, its alternates left out.
    fn objects(&self) -> usize {
        let store = self.kept(|kept| kept.store.clone().unwrap());
        files(&store.join("store.git/objects")).len() - 1
    }

    /// The report of a run, each worktree's as `<name>: <with> <files>`; panics without news.
    fn found(&self) -> Vec<String> {
        let mut news = self.run();
        assert_eq!(news.len(), 1, "{news:?}");
        let (project, report) = news.remove(0);
        assert_eq!(project, self.project.id);
        told(&report)
    }

    /// The report kept.
    fn report(&self) -> Vec<String> {
        told(&lock(&self.radar.repos).kept[&self.project.id].report)
    }

    fn kept<T>(&self, of: impl FnOnce(&mut Kept) -> T) -> T {
        of(lock(&self.radar.repos)
            .kept
            .get_mut(&self.project.id)
            .unwrap())
    }
}

/// A report in short: `one: two[a b!+3] three~[c] two{d} ?2 size`: a file it does not have with a
/// `!`, a conflict of before the last change with a `~`, the files too large to compare in braces.
fn told(report: &[WorktreeConflicts]) -> Vec<String> {
    let name = |path: &str| path.rsplit('/').next().unwrap().to_owned();
    let with = |with: &ConflictWith| {
        let more = match with.more {
            0 => String::new(),
            more => format!("+{more}"),
        };
        let old = if with.old { "~" } else { "" };
        let files = with
            .files
            .iter()
            .map(|file| match with.absent.contains(file) {
                true => format!("{file}!"),
                false => file.clone(),
            });
        let files: Vec<_> = files.collect();
        (format!(" {}{old}", with.name), files.join(" ") + &more)
    };
    (report.iter())
        .map(|w| {
            let sure = w.with.iter().map(with);
            let sure = sure.map(|(name, files)| format!("{name}[{files}]"));
            let large = w.large.iter().map(with);
            let large = large.map(|(name, files)| format!("{name}{{{files}}}"));
            let others: String = sure.chain(large).collect();
            let not = |not: &Unchecked| format!(" ?{} {:?}", not.others, not.why).to_lowercase();
            let unchecked: String = w.unchecked.iter().map(not).collect();
            format!("{}:{others}{unchecked}", name(&w.path))
        })
        .collect()
}

/// Every file under `dir` with its bytes and time; an object's time is left out (git refreshes
/// one it meets again, which the human accepted for the snapshots, 27.2).
fn files(dir: &Path) -> BTreeMap<PathBuf, (Vec<u8>, Option<SystemTime>)> {
    let mut found = BTreeMap::new();
    let mut folders = vec![dir.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let object = path.components().any(|c| c.as_os_str() == "objects");
            let time = std::fs::metadata(&path).unwrap().modified().ok();
            let time = time.filter(|_| !object);
            found.insert(path.clone(), (std::fs::read(&path).unwrap(), time));
        }
    }
    found
}

#[test]
fn two_worktrees_that_change_the_same_lines_conflict_and_nothing_of_theirs_changes() {
    let w = World::new(&["one", "two", "three"]);
    // One's is committed, two's is not: staged, changed again and untracked work counts.
    w.write("one", "a", &edited(1, "one"));
    w.write("one", "new", "one\n");
    w.commit("one");
    w.write("two", "a", &edited(1, "two"));
    run(&w.at("two"), &["add", "a"]);
    w.write("two", "a", &edited(1, "two again"));
    w.write("two", "new", "two\n");
    // Three changes the same file elsewhere, and an ignored file.
    w.write("three", "a", &edited(8, "three"));
    w.write("three", "x.log", "x");
    let before = files(&w.top);
    assert_eq!(w.found(), ["one: two[a new]", "two: one[a new]"]);
    // Every worktree, index, ref and object is as it was, byte for byte, and none was added.
    let mut after = files(&w.top);
    after.retain(|path, _| !path.starts_with(w.at("hive")));
    assert_eq!(after, before);
    // The main branch is not worked out against itself.
    let main = w.kept(|kept| kept.sides[&w.project.path].fork.clone());
    assert_eq!(main, None);
    // What git wrote is in Hive's store.
    assert!(w.objects() > 0);
}

/// What a restore sets aside in a worktree is Hive's (37.13), left there or staged by an agent's
/// `git add -A`; once committed it is a file like any other, and so is one of another name.
#[test]
fn what_a_restore_set_aside_is_not_a_worktrees_work() {
    let w = World::new(&["one", "two"]);
    std::fs::create_dir(w.at("one").join("sub")).unwrap();
    for name in ["one", "two"] {
        w.write(name, "sub/.hive-restore-12.tmp", name);
    }
    assert_eq!(w.run(), []);
    // Staged in one, then in both.
    for name in ["one", "two"] {
        run(&w.at(name), &["add", "-A"]);
        w.changed(name);
        assert_eq!(w.run(), []);
    }
    for name in ["one", "two"] {
        w.write(name, ".hive-restore-mine.tmp", name);
        w.changed(name);
    }
    run(&w.at("one"), &["add", "-A"]);
    let mine = ".hive-restore-mine.tmp";
    let expected = [format!("one: two[{mine}]"), format!("two: one[{mine}]")];
    assert_eq!(w.found(), expected);
    for name in ["one", "two"] {
        std::fs::remove_file(w.at(name).join(mine)).unwrap();
        w.commit(name);
        w.changed(name);
    }
    let both = "sub/.hive-restore-12.tmp";
    let expected = [format!("one: two[{both}]"), format!("two: one[{both}]")];
    assert_eq!(w.found(), expected);
}

#[test]
fn the_main_branch_comes_first_with_its_own_uncommitted_work_and_is_not_marked() {
    let w = World::new(&["one", "two"]);
    w.write("one", "a", &edited(1, "one"));
    w.write("one", "b", &edited(1, "one"));
    w.write("two", "b", &edited(1, "two"));
    w.commit("repo");
    w.write("repo", "a", &edited(1, "main"));
    assert_eq!(w.found(), ["one: main[a] two[b]", "two: one[b]"]);
    let with = w.kept(|kept| kept.report[0].with[0].worktree.clone());
    assert_eq!(with, Some(w.project.path.clone()));
    // Committed there: the same.
    w.commit("repo");
    w.changed("repo");
    assert_eq!(w.run(), []);
    assert_eq!(w.report(), ["one: main[a] two[b]", "two: one[b]"]);
}

#[test]
fn what_the_main_branch_brought_the_other_side_is_told_of_the_main_branch_only() {
    let mut w = World::new(&["old", "older"]);
    w.write("old", "a", &edited(1, "old"));
    w.write("old", "b", &edited(1, "old"));
    w.write("older", "a", &edited(1, "older"));
    w.write("repo", "a", &edited(1, "main"));
    w.commit("repo");
    // `new` has the main branch's `a`, and shares only `b` with `old`.
    w.add("new");
    w.write("new", "b", &edited(1, "new"));
    let found = w.found();
    // Both `old` and `older` changed `a` themselves: they conflict on it with each other too.
    let expected = [
        "old: main[a] older[a] new[b]",
        "older: main[a] old[a]",
        "new: old[b]",
    ];
    assert_eq!(found, expected);
    // The other way round: `new` listed before `old`.
    w.project.worktrees.swap(1, 3);
    w.changed("old");
    let found = w.found();
    assert_eq!(found[0], "new: old[b]");
    // Sharing only a file that merges: nothing is told of the two, though git finds `a`.
    w.write("new", "b", &edited(8, "new"));
    w.changed("new");
    let expected = ["older: main[a] old[a]", "old: main[a] older[a]"];
    assert_eq!(w.found(), expected);
    // Nothing is told of the two before a change is not that nothing is there after it.
    w.radar.stop();
    w.changed("new");
    let new = "new: ?3 waiting";
    let old = "old: main[a] older[a] ?1 waiting";
    assert_eq!(w.found(), [new, "older: main[a] old[a] ?1 waiting", old]);
}

#[test]
fn what_the_main_branch_brought_and_took_back_is_told_of_the_two() {
    let mut w = World::new(&["one"]);
    w.write("one", "a", &edited(1, "one"));
    w.write("one", "b", &edited(1, "one"));
    w.write("repo", "a", &edited(1, "main"));
    w.commit("repo");
    w.add("two");
    w.write("two", "b", &edited(8, "two"));
    w.write("repo", "a", TEXT);
    w.commit("repo");
    // One merges with the main branch as it is now, not with what two has of it.
    assert_eq!(w.found(), ["one: two[a]", "two: one[a]"]);
}

#[test]
fn every_kind_of_conflict_is_found_and_a_clean_rename_is_not() {
    let w = World::new(&["one", "two"]);
    w.write("repo", "bin", "\0one");
    // Each its own text, so git sees which file was renamed.
    let text = |file: &str| -> String { (0..10).map(|i| format!("{file} {i}\n")).collect() };
    w.write("repo", "gone", &text("gone"));
    w.write("repo", "moved", &text("moved"));
    w.write("repo", "space d\n\u{e9}", TEXT);
    w.commit("repo");
    for name in ["one", "two"] {
        run(&w.at(name), &["reset", "-q", "--hard", "main"]);
        // Both renamed one file differently, and changed a binary one.
        w.write(name, "bin", &format!("\0{name}2"));
        w.write(name, "space d\n\u{e9}", &edited(1, name));
        std::fs::rename(w.at(name).join("a"), w.at(name).join(format!("{name}-a"))).unwrap();
    }
    // Deleted on one side, changed on the other.
    std::fs::remove_file(w.at("one").join("gone")).unwrap();
    w.write("two", "gone", &format!("{}two\n", text("gone")));
    // Renamed on one side, changed on the other: git follows it, and it merges.
    std::fs::rename(w.at("one").join("moved"), w.at("one").join("moved2")).unwrap();
    w.write("two", "moved", &format!("{}two\n", text("moved")));
    // A file on one side, a folder of that name on the other.
    w.write("one", "both", "file");
    w.write("two", "both/x", "in a folder");
    w.found();
    let mut files = w.kept(|kept| kept.report[0].with[0].files.clone());
    assert!(files.iter().any(|f| f.starts_with("both")), "{files:?}");
    files.retain(|f| !f.starts_with("both"));
    let expected = ["a", "bin", "gone", "one-a", "space d\n\u{e9}", "two-a"];
    assert_eq!(files, expected);
}

#[test]
fn a_submodule_two_worktrees_moved_differently_conflicts() {
    let w = World::new(&["one", "two"]);
    let sub = w.at("sub");
    std::fs::create_dir(&sub).unwrap();
    run(&sub, &["init", "-q", "-b", "main"]);
    for name in ["x", "y", "z"] {
        commit(&sub, name);
    }
    let link = |worktree: &str, at: &str| {
        let id = text(&git::output(&sub, &["rev-parse", at], &[0]).unwrap());
        let info = format!("160000,{id},sub");
        let dir = w.at(worktree);
        run(&dir, &["update-index", "--add", "--cacheinfo", &info]);
        run(&dir, &["commit", "-q", "-m", at]);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
    };
    link("repo", "main~2");
    for (name, at) in [("one", "main~1"), ("two", "main")] {
        run(&w.at(name), &["reset", "-q", "--hard", "main"]);
        link(name, at);
    }
    assert_eq!(w.found(), ["one: two[sub]", "two: one[sub]"]);
}

#[test]
fn an_unborn_an_unrelated_and_a_detached_worktree() {
    let mut w = World::new(&["one", "alone"]);
    w.write("one", "a", &edited(1, "one"));
    // An orphan branch's history is nobody's to merge.
    run(&w.at("alone"), &["checkout", "-q", "--orphan", "x"]);
    w.write("alone", "a", "alone\n");
    w.commit("alone");
    // No commit yet.
    let path = w.at("unborn").display().to_string();
    let add = ["worktree", "add", "-q", "--orphan", "-b", "unborn", &path];
    run(&w.at("repo"), &add);
    w.list("unborn", Some("unborn"));
    w.write("unborn", "a", "unborn\n");
    // Detached: a commit as any other.
    let path = w.at("off").display().to_string();
    run(&w.at("repo"), &["worktree", "add", "-q", "--detach", &path]);
    w.list("off", None);
    w.write("off", "a", &edited(1, "off"));
    assert_eq!(w.found(), ["one: off[a]", "off: one[a]"]);
    // The main branch without one: there is nothing to read the others against.
    run(&w.at("repo"), &["checkout", "-q", "--orphan", "new"]);
    w.changed("repo");
    let all = ["one", "alone", "unborn", "off"].map(|name| format!("{name}: ?4 failed"));
    assert_eq!(w.found(), all);
}

#[test]
fn in_a_jj_repository_the_trunk_is_the_main_branch_and_the_main_worktree_a_side() {
    let mut w = World::new(&["one"]);
    w.write("one", "a", &edited(1, "one"));
    run(&w.at("repo"), &["switch", "-q", "--detach"]);
    w.project.worktrees[0].branch = None;
    w.project.worktrees[0].name = "repo".into();
    w.write("repo", "a", &edited(1, "here"));
    // Without a trunk the main worktree is what the others are merged with.
    assert_eq!(w.found(), ["one: repo[a]"]);
    w.project.trunk = Some("main".into());
    w.changed("one");
    assert_eq!(w.found(), ["repo: one[a]", "one: repo[a]"]);
    // The trunk moved.
    w.commit("repo");
    run(&w.at("repo"), &["branch", "-f", "main", "HEAD"]);
    w.changed("repo");
    assert_eq!(w.found(), ["one: main[a]"]);
    assert_eq!(w.kept(|kept| kept.report[0].with[0].worktree.clone()), None);
    // A trunk that is gone: compared with nothing, and said so.
    run(&w.at("repo"), &["branch", "-m", "main", "other"]);
    w.changed("repo");
    let expected = ["repo: ?2 failed", "one: ?2 failed"];
    assert_eq!(w.found(), expected);
}

#[test]
fn a_bare_repository_has_a_main_branch_without_a_worktree_to_read() {
    let mut w = World::new(&["one"]);
    let bare = w.at("bare");
    run(&w.at("repo"), &["clone", "-q", "--bare", ".", "../bare"]);
    w.write("one", "a", &edited(1, "one"));
    w.project.id = bare.display().to_string();
    w.project.path = bare.display().to_string();
    w.project.worktrees[0] = worktree(&bare, Some("main"), true);
    // Its worktree's objects are not the bare repository's own.
    run(&bare, &["worktree", "add", "-q", "-b", "two", "../two"]);
    w.project.worktrees.pop();
    w.list("two", Some("two"));
    w.write("two", "a", &edited(1, "two"));
    assert_eq!(w.run(), []);
    let main = w.kept(|kept| kept.sides[&bare.display().to_string()].read.clone());
    assert!(matches!(main, Read::Commit(_)), "{main:?}");
}

#[test]
fn a_shallow_clone_is_compared_and_one_made_whole_again_too() {
    let mut w = World::new(&[]);
    for name in ["x", "y"] {
        commit(&w.at("repo"), name);
    }
    let url = format!("file://{}", w.at("repo").display());
    let clone = ["clone", "-q", "--depth", "1", &url, "shallow"];
    run(&w.top, &clone);
    let dir = w.at("shallow");
    w.project.id = dir.display().to_string();
    w.project.path = w.project.id.clone();
    w.project.worktrees[0] = worktree(&dir, Some("main"), true);
    for name in ["one", "two"] {
        let path = w.at(name).display().to_string();
        run(&dir, &["worktree", "add", "-q", "-b", name, &path]);
        w.list(name, Some(name));
        w.write(name, "a", &edited(1, name));
    }
    assert_eq!(w.found(), ["one: two[a]", "two: one[a]"]);
    let own = |kept: &mut Kept| {
        Store {
            dir: kept.store.clone().unwrap(),
        }
        .bare()
        .join("shallow")
    };
    assert!(w.kept(own).exists());
    run(&dir, &["fetch", "-q", "--unshallow"]);
    w.write("two", "a", &edited(8, "two"));
    w.changed("two");
    assert_eq!(w.found(), [""; 0]);
    assert!(!w.kept(own).exists());
    // One that cannot be read is an error, not a whole history, nor is one too large…
    let repo = Repo::of(&dir).unwrap();
    let store = Store {
        dir: w.kept(|kept| kept.store.clone().unwrap()),
    };
    let ends = dir.join(".git/shallow");
    std::fs::write(&ends, vec![b'\n'; SHALLOW_LIMIT as usize]).unwrap();
    shallow(&repo, &store).unwrap();
    std::fs::write(&ends, vec![b'\n'; SHALLOW_LIMIT as usize + 1]).unwrap();
    assert!(shallow(&repo, &store).is_err());
    std::fs::remove_file(&ends).unwrap();
    // …or one nobody ever writes to, which is said of every worktree.
    nix::unistd::mkfifo(&ends, nix::sys::stat::Mode::S_IRWXU).unwrap();
    w.changed("two");
    assert_eq!(w.found(), ["one: ?2 failed", "two: ?2 failed"]);
    // Nor is an old one that cannot be taken away.
    std::fs::remove_file(&ends).unwrap();
    std::fs::remove_file(store.bare().join("shallow")).unwrap_or(());
    std::fs::create_dir_all(store.bare().join("shallow")).unwrap();
    assert!(shallow(&repo, &store).is_err());
}

#[test]
fn no_merge_driver_filter_or_hook_runs_and_built_in_drivers_do() {
    let w = World::new(&["one", "two"]);
    let spy = w.at("spy");
    let root = w.at("repo");
    let ran = format!("echo ran >> '{}'; cat", spy.display());
    run(&root, &["config", "merge.spy.driver", &ran]);
    run(&root, &["config", "filter.spy.clean", &ran]);
    run(&root, &["config", "core.fsmonitor", &ran]);
    for hook in ["post-index-change", "reference-transaction", "pre-commit"] {
        let path = root.join(".git/hooks").join(hook);
        crate::program::write_program(&path, format!("#!/bin/sh\n{ran}\n"));
    }
    for name in ["one", "two"] {
        w.write(
            name,
            ".gitattributes",
            "a merge=spy filter=spy\nb merge=union\n",
        );
        w.write(name, "a", &edited(1, name));
        w.write(name, "b", &edited(1, name));
        // Nor any of a repository in it, one it follows or not.
        for nested in ["followed", "alone"] {
            let nested = w.at(name).join(nested);
            std::fs::create_dir(&nested).unwrap();
            run(&nested, &["init", "-q", "-b", "main"]);
            commit(&nested, name);
            std::fs::write(nested.join(".gitattributes"), "* filter=spy\n").unwrap();
            run(&nested, &["config", "filter.spy.clean", &ran]);
            run(&nested, &["config", "core.fsmonitor", &ran]);
            std::fs::write(nested.join(name), "changed").unwrap();
        }
        let id = git::output(&w.at(name).join("followed"), &["rev-parse", "HEAD"], &[0]);
        let link = format!("160000,{},followed", text(&id.unwrap()));
        run(
            &w.at(name),
            &["update-index", "--add", "--cacheinfo", &link],
        );
    }
    let _ = std::fs::remove_file(&spy);
    assert_eq!(w.found(), ["one: two[a followed]", "two: one[a followed]"]);
    assert!(!spy.exists(), "a program of the repository ran");
}

#[test]
fn a_run_reads_only_what_changed_and_merges_only_new_pairs() {
    let mut w = World::new(&["one", "two", "three"]);
    for name in ["one", "two", "three"] {
        w.write(name, "a", &edited(1, name));
    }
    assert_eq!(w.found().len(), 3);
    let known = |w: &World| w.kept(|kept| (kept.sides.clone(), kept.answers.clone()));
    let (sides, merges) = known(&w);
    // Each with the main branch too.
    assert_eq!(merges.len(), 6);
    // Nothing changed: no git at all.
    {
        lock(&w.radar.changed).look = true;
        let git = fake::on("-C", Act::Hang);
        assert_eq!(w.run(), []);
        assert!(git.pids("hung").is_empty());
    }
    assert_eq!(known(&w), (sides.clone(), merges.clone()));
    // A file already changed is changed again, its status the same: seen by its time.
    w.write("one", "a", &edited(1, "one again"));
    assert_eq!(w.run(), []);
    assert_eq!(known(&w), (sides.clone(), merges.clone()));
    lock(&w.radar.changed).look = true;
    assert_eq!(w.run(), []);
    let (now, new) = known(&w);
    let top = w.top.clone();
    let path = |name: &str| top.join(name).display().to_string();
    assert_ne!(now[&path("one")], sides[&path("one")]);
    assert_eq!(now[&path("two")], sides[&path("two")]);
    // The pairs of one are new, the others' answers are those of before.
    assert_eq!(new.len(), 6);
    let same = new.iter().filter(|(key, answer)| merges[*key] == **answer);
    let mut same: Vec<_> = same.map(|(key, _)| key.clone()).collect();
    same.sort();
    let (two, three) = (path("two"), path("three"));
    assert_eq!(
        same,
        [pair(MAIN, &three), pair(MAIN, &two), pair(&two, &three)]
    );
    // A new file, once its status tells.
    w.write("one", "c", "c");
    lock(&w.radar.changed).look = true;
    assert_eq!(w.run(), []);
    assert_eq!(known(&w).0, now);
    let status = |changes| {
        Some(WorktreeStatus {
            changes,
            added: 0,
            removed: 0,
            ahead: None,
            behind: None,
            merged: false,
            last_commit_ms: 0,
        })
    };
    w.radar.noted(&path("one"), &status(2));
    assert_eq!(w.run(), []);
    let (now, _) = known(&w);
    assert_eq!(now[&path("one")].tip().unwrap().dirty.len(), 2);
    // The same status again is no news.
    w.radar.noted(&path("one"), &status(2));
    assert_eq!(lock(&w.radar.changed).stale.len(), 0);
    // One said to be clean is its `HEAD`, with no snapshot…
    run(&w.at("one"), &["reset", "-q", "--hard"]);
    std::fs::remove_file(w.at("one").join("c")).unwrap();
    w.radar.noted(&path("one"), &status(0));
    {
        let git = fake::on("write-tree", Act::Hang);
        assert_eq!(w.found(), ["two: three[a]", "three: two[a]"]);
        assert!(git.pids("hung").is_empty());
    }
    // …unless an agent edited it meanwhile.
    w.write("one", "a", &edited(1, "one"));
    w.radar.touched(&path("one"));
    w.radar.noted(&path("one"), &status(1));
    w.radar.noted(&path("one"), &status(0));
    assert_eq!(w.found().len(), 3);
    // Told twice while its repository rests, it is still read then, and looked at.
    w.write("one", "a", &edited(1, "one once more"));
    // What was found of it is told as an old answer meanwhile, once.
    w.changed("one");
    let news = w.at_once().news;
    let old = [
        "one: two~[a] three~[a] ?1 waiting",
        "two: one~[a] three[a]",
        "three: one~[a] two[a]",
    ];
    assert_eq!(told(&news[0].1), old);
    w.changed("one");
    lock(&w.radar.changed).look = true;
    assert_eq!(w.at_once().news, []);
    lock(&w.radar.changed).look = true;
    let before = known(&w).0;
    w.write("two", "a", &edited(1, "two once more"));
    assert_eq!(w.at_once().news, []);
    assert_eq!(known(&w).0, before);
    assert_eq!(w.found().len(), 3);
    let after = known(&w).0;
    assert!(
        ["one", "two"]
            .iter()
            .all(|name| after[&path(name)] != before[&path(name)])
    );
    // Nor are two looks forgotten when nothing else is told.
    w.write("two", "a", &edited(1, "two at last"));
    for _ in 0..2 {
        lock(&w.radar.changed).look = true;
        assert_eq!(w.at_once().news, []);
    }
    assert_eq!(w.run(), []);
    assert_ne!(known(&w).0[&path("two")], after[&path("two")]);
    // Another branch there, then a worktree removed, though it was to be read.
    run(&w.at("one"), &["switch", "-q", "-c", "other"]);
    w.project.worktrees[1].branch = Some("other".into());
    assert_eq!(w.run(), []);
    assert_eq!(known(&w).0[&path("one")].branch.as_deref(), Some("other"));
    w.changed("one");
    assert_eq!(w.at_once().news.len(), 1);
    w.project.worktrees.remove(1);
    assert_eq!(w.found(), ["two: three[a]", "three: two[a]"]);
    assert!(!w.unfinished() && !known(&w).0.contains_key(&path("one")));
    assert_eq!(known(&w).1.len(), 3);
    // The main one alone: nothing is told, read or kept.
    w.project.worktrees.truncate(1);
    assert_eq!(w.found(), [""; 0]);
    assert_eq!(
        w.kept(|kept| (kept.sides.len(), kept.store.clone())),
        (0, None)
    );
    w.changed("repo");
    assert_eq!(w.run(), []);
    assert_eq!(w.kept(|kept| kept.store.clone()), None);
}

#[test]
fn a_file_written_while_it_is_read_is_read_again() {
    let w = World::new(&["one"]);
    w.write("one", "a", &edited(1, "one"));
    assert_eq!(w.run(), []);
    let path = w.path("one");
    let marked = |kept: &mut Kept| {
        kept.look = true;
        match &mut kept.sides.get_mut(&path).unwrap().read {
            Read::Commit(tip) => tip.marks.take(),
            read => panic!("{read:?}"),
        }
    };
    assert!(w.kept(marked).is_some());
    // As if it had been: the marks are none, whatever the files are.
    assert_eq!(w.run(), []);
    assert!(w.kept(marked).is_some());
    // One written as it is read.
    let dir = w.kept(|kept| kept.store.clone().unwrap());
    let stopped = AtomicBool::new(false);
    let run = Run {
        store: &Store { dir },
        limits: &LIMITS,
        until: Instant::now() + LIMITS.budget,
        stopped: &stopped,
    };
    let file = w.at("one").join("a");
    let git = fake::before("write-tree", &format!("echo more >> '{}'", file.display()));
    let read = run.read(&w.project.worktrees[1], true, 100).unwrap();
    assert!(
        matches!(&read, (Read::Commit(tip), 1..) if tip.marks.is_none()),
        "{read:?}"
    );
    drop(git);
    // Once the service ends, no git is run.
    stopped.store(true, Ordering::SeqCst);
    let git = fake::on("-C", Act::Hang);
    let read = run.read(&w.project.worktrees[1], true, 100);
    assert_eq!(read, Err(NotCompared::Waiting));
    assert!(git.pids("hung").is_empty());
    drop(git);
    let a = [b"a".to_vec()];
    // The marks tell a size, a time and a file that is gone.
    let dir = w.at("one");
    let was = marks(&dir, &a, None);
    assert_eq!(marks(&dir, &a, None), was);
    w.write("one", "a", "x");
    assert_ne!(marks(&dir, &a, None), was);
    std::fs::remove_file(dir.join("a")).unwrap();
    assert_ne!(marks(&dir, &a, None), was);
    assert_ne!(marks(&dir, &a, None), marks(&dir, &[], None));
}

#[test]
fn an_edit_of_the_old_name_of_a_renamed_file_is_told() {
    // Lines 1 and 8 of one's, which renamed it; the main branch has 1, two 8.
    let both = edited(1, "one").replace("8\n", "one\n");
    for rebased in [false, true] {
        let mut w = World::new(&["one"]);
        std::fs::rename(w.at("one/a"), w.at("one/new")).unwrap();
        w.write("one", "new", &both);
        if !rebased {
            w.add("two");
        }
        w.write("repo", "a", &edited(1, "main"));
        w.commit("repo");
        if rebased {
            w.add("two");
        }
        let text = std::fs::read_to_string(w.at("two/a")).unwrap();
        w.write("two", "a", &text.replace("8\n", "two\n"));
        // Two never changed a file named `new`, and one conflicts with the main branch there.
        assert_eq!(w.found(), ["one: main[new] two[new]", "two: one[new!]"]);
    }
}

#[test]
fn a_file_added_in_a_renamed_folder_is_told() {
    let w = World::new(&["one", "two", "three"]);
    for file in ["x", "y", "z"] {
        w.write(
            "repo",
            &format!("old/{file}"),
            &format!("{file}\n").repeat(9),
        );
    }
    w.commit("repo");
    for name in ["one", "two", "three"] {
        run(&w.at(name), &["reset", "-q", "--hard", "main"]);
    }
    std::fs::rename(w.at("one/old"), w.at("one/new")).unwrap();
    w.write("two", "old/added", "added\n");
    w.write("three", "b", "three\n");
    let found = w.found();
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].starts_with("one: two["), "{found:?}");
    assert!(found[1].starts_with("two: one["), "{found:?}");
}

#[test]
fn what_the_main_branch_renamed_is_followed() {
    let mut w = World::new(&["one"]);
    w.write("one", "a", &edited(1, "one"));
    run(&w.at("repo"), &["mv", "a", "moved"]);
    w.commit("repo");
    w.add("two");
    w.write("two", "moved", &edited(1, "two"));
    // They share no file they changed by name, and one merges with the main branch. Git names it
    // as it is now: `one` has none of that name.
    assert_eq!(w.found(), ["one: two[moved!]", "two: one[moved]"]);
    // Only the one that left before that has another name for something: the others are not
    // merged with each other for it.
    let strayed = |name: &str| {
        let path = w.path(name);
        w.kept(|kept| {
            let since = kept.sides[&path].fork.as_ref().unwrap().since.as_ref();
            since.unwrap().as_ref().unwrap().strayed
        })
    };
    assert!(strayed("one") && !strayed("two"));
}

#[test]
fn a_file_added_in_a_folder_the_main_branch_renamed_is_followed() {
    let mut w = World::new(&[]);
    w.write("repo", "old/x", "x\nx\n");
    w.commit("repo");
    w.add("one");
    w.write("one", "old/added", "one\n");
    run(&w.at("repo"), &["mv", "old", "new"]);
    w.commit("repo");
    w.add("two");
    w.write("two", "new/added", "two\n");
    // Git would put it in the new folder, and asks: with the main branch too.
    let one = "one: main[new/added!] two[new/added!]";
    assert_eq!(w.found(), [one, "two: one[new/added]"]);
}

#[test]
fn worktrees_that_share_commits_of_their_own_are_merged_from_there() {
    let mut w = World::new(&["one"]);
    w.write("one", "a", &edited(1, "one"));
    w.commit("one");
    let path = w.path("two");
    run(&w.at("one"), &["worktree", "add", "-q", "-b", "two", &path]);
    w.list("two", Some("two"));
    assert_eq!(w.run(), []);
    // One takes its change back: since the main branch it changed nothing, since two it did.
    w.write("one", "a", TEXT);
    w.commit("one");
    w.changed("one");
    w.write("two", "a", &edited(1, "two"));
    w.changed("two");
    assert_eq!(w.found(), ["one: two[a]", "two: one[a]"]);
    // A file only one of them has.
    w.write("two", "a", &edited(1, "one"));
    w.write("two", "c", "c");
    w.changed("two");
    assert_eq!(w.found(), [""; 0]);
}

#[test]
fn histories_that_cross_or_never_met_are_not_merged() {
    let w = World::new(&["one", "two"]);
    for name in ["one", "two"] {
        w.write(name, name, name);
        w.commit(name);
        run(&w.at(name), &["branch", &format!("{name}-was")]);
    }
    // Each merged the other as it was.
    run(&w.at("one"), &["merge", "-q", "-m", "m", "two-was"]);
    run(&w.at("two"), &["merge", "-q", "-m", "m", "one-was"]);
    assert_eq!(w.found(), ["one: ?1 history", "two: ?1 history"]);
    // So did the main branch.
    run(&w.at("one"), &["reset", "-q", "--hard", "one-was"]);
    w.write("repo", "main", "main");
    w.commit("repo");
    run(&w.at("repo"), &["branch", "was"]);
    run(&w.at("repo"), &["merge", "-q", "-m", "m", "one-was"]);
    run(&w.at("one"), &["merge", "-q", "-m", "m", "was"]);
    ["repo", "one"].iter().for_each(|name| w.changed(name));
    assert_eq!(w.found(), ["one: ?2 history", "two: ?1 history"]);
    // The main branch joined two histories, and each side left one of them.
    let w = World::new(&["one", "two"]);
    run(&w.at("two"), &["checkout", "-q", "--orphan", "other"]);
    run(&w.at("two"), &["rm", "-q", "-r", "-f", "."]);
    w.write("two", "c", "c");
    w.commit("two");
    let merge = ["merge", "-q", "--allow-unrelated-histories", "-m", "m"];
    run(&w.at("repo"), &[&merge[..], &["other"]].concat());
    w.write("one", "x", "one");
    w.write("two", "x", "two");
    assert_eq!(w.run(), []);
}

#[test]
fn a_merge_that_reads_too_much_is_not_begun() {
    let mut w = World::new(&["one", "two"]);
    let text = edited(1, "one");
    w.write("one", "a", &text);
    w.write("two", "a", &text.replace("one", "two"));
    let all = (TEXT.len() + 2 * text.len()) as u64;
    w.radar.limits.merge = all - 1;
    let git = fake::on("merge-tree", Act::Hang);
    assert_eq!(w.found(), ["one: ?1 size", "two: ?1 size"]);
    // It is an answer: not asked again.
    assert!(!w.unfinished());
    assert!(git.pids("hung").is_empty());
    drop(git);
    w.radar.limits.merge = all;
    w.changed("one");
    w.write("one", "a", &text.replace("one", "new"));
    assert_eq!(w.found(), ["one: two[a]", "two: one[a]"]);
    // The main branch's the same.
    w.write("repo", "a", &text.replace("one", "me!"));
    w.changed("repo");
    assert_eq!(w.found(), ["one: main[a] two[a]", "two: main[a] one[a]"]);
    w.radar.limits.merge = all - 1;
    w.write("repo", "a", &text.replace("one", "me?"));
    w.changed("repo");
    let found = ["one: two[a] ?1 size", "two: one[a] ?1 size"];
    assert_eq!(w.found(), found);
}

#[test]
fn a_large_file_both_changed_is_told_apart_and_the_others_are_compared() {
    let mut w = World::new(&["one", "two"]);
    // Names git's attributes must be told of in quotes, or as no pattern.
    let odd = ["lock ", "st*r", "q\"[x]\\", "!d/#\u{e9}\t"];
    let text = |by: &str, line: usize| edited(line, &format!("{by}{}", "x".repeat(40)));
    odd.iter().for_each(|file| w.write("repo", file, TEXT));
    w.commit("repo");
    for name in ["one", "two"] {
        run(&w.at(name), &["reset", "-q", "--hard", "main"]);
    }
    for file in odd {
        w.write("one", file, &text("one", 1));
        w.write("two", file, &text("two", 1));
    }
    w.write("one", "a", &edited(1, "one"));
    w.write("two", "a", &edited(1, "two"));
    // The pattern `st*r` would name it too.
    w.write("one", "star", "one");
    w.write("two", "star", "two");
    // Changed by both far apart: git, not told to merge it, says that it conflicts.
    w.write("one", "b", &text("one", 1));
    w.write("two", "b", &text("two", 8));
    w.radar.limits.file = 50;
    let files = "!d/#\u{e9}\t b lock  q\"[x]\\ st*r";
    let found = |files: &str| {
        let sides = [("one", "two"), ("two", "one")];
        sides.map(|(w, other)| format!("{w}: {other}[a star] {other}{{{files}}}"))
    };
    assert_eq!(w.found(), found(files));
    // Only such files: no word of a conflict, nor of none.
    for name in ["one", "two"] {
        w.write(name, "a", TEXT);
        std::fs::remove_file(w.at(name).join("star")).unwrap();
        w.changed(name);
    }
    let only = [
        format!("one: two{{{files}}}"),
        format!("two: one{{{files}}}"),
    ];
    assert_eq!(w.found(), only);
    // The very largest that is merged.
    let largest = files_of(&w, "one").values().max().copied().unwrap();
    w.radar.limits.file = largest;
    ["one", "two"].iter().for_each(|name| w.changed(name));
    w.write("one", "b", &text("one", 1).replace("one", "ONE"));
    let merged = "!d/#\u{e9}\t lock  q\"[x]\\ st*r";
    let merged = [format!("one: two[{merged}]"), format!("two: one[{merged}]")];
    assert_eq!(w.found(), merged);
}

#[test]
fn a_large_file_that_conflicts_whatever_is_in_it_is_told_as_a_conflict() {
    let mut w = World::new(&["one", "two"]);
    w.radar.limits.file = 15;
    // Deleted by one and edited by the other, then added by both: nothing like the other.
    let new = |by: &str| format!("{by}\n").repeat(20);
    std::fs::remove_file(w.at("one/a")).unwrap();
    w.write("two", "a", &edited(1, "two"));
    for name in ["one", "two"] {
        w.write(name, "new", &new(name));
    }
    assert_eq!(w.found(), ["one: two[a! new]", "two: one[a new]"]);
    // By the main branch the same.
    w.write("repo", "a", &edited(1, "main"));
    w.write("repo", "new", &new("main"));
    w.changed("repo");
    let found = [
        "one: main[a! new] two[a! new]",
        "two: main[new] one[a new] main{a}",
    ];
    assert_eq!(w.found(), found);
}

#[test]
fn a_worktree_whose_index_is_no_file_is_not_compared() {
    let w = World::new(&["one", "two"]);
    w.write("one", "a", &edited(1, "one"));
    w.write("two", "a", &edited(1, "two"));
    let index = w.at("repo/.git/worktrees/one/index");
    std::fs::remove_file(&index).unwrap();
    std::fs::create_dir(&index).unwrap();
    assert_eq!(w.found(), ["one: ?2 failed", "two: ?1 failed"]);
}

#[test]
fn whose_a_conflict_is_waits_for_the_main_branchs_answer() {
    let mut w = World::new(&["one"]);
    w.write("one", "a", &edited(1, "one"));
    w.write("one", "b", &edited(1, "one"));
    w.write("repo", "a", &edited(1, "main"));
    w.commit("repo");
    w.add("two");
    w.write("two", "c", "two\n");
    w.write("one", "c", "one\n");
    let all = ["one: main[a] two[c]", "two: one[c]"];
    assert_eq!(w.found(), all);
    // Of the main branch and the worktree `name`.
    let set_of = |name: &str, merge: Option<Merge>| {
        let key = pair(MAIN, &w.path(name));
        w.kept(|kept| {
            let mut answer = kept.answers.remove(&key);
            if let (Some(answer), Some(merge)) = (&mut answer, merge) {
                answer.merge = merge;
                kept.answers.insert(key.clone(), answer.clone());
            }
            told(&w.radar.report(kept, &w.project))
        })
    };
    let set = |merge| set_of("one", merge);
    let not = Merge::Not(NotCompared::Failed);
    assert_eq!(set(Some(not.clone())), ["one: two[c] ?1 failed", all[1]]);
    // It conflicts with it nowhere: what it brought two is told of the two.
    let clean = ["one: two[a c]", "two: one[a c]"];
    assert_eq!(set(Some(Merge::Clean)), clean);
    assert_eq!(set(None), ["one: two[c] ?1 waiting", all[1]]);
    // Nothing else between the two: not blamed, nor told as clean.
    std::fs::remove_file(w.at("two/c")).unwrap();
    w.write("two", "b", &edited(8, "two"));
    w.changed("two");
    assert_eq!(w.found(), ["one: main[a]"]);
    // The other, whose part in it is none, is not asked about.
    let found = ["one: main[a]", "two: ?1 failed"];
    assert_eq!(set_of("two", Some(not.clone())), found);
    assert_eq!(set_of("two", Some(Merge::Clean)), found[..1]);
    assert_eq!(set(Some(not)), ["one: ?2 failed", "two: ?1 failed"]);
    assert_eq!(set(None), ["one: ?2 waiting", "two: ?1 waiting"]);
}

/// A small tree: files by path, their contents in lines.
type Tree = BTreeMap<String, Vec<u64>>;

/// A few random changes to `tree`; `random(n)` is under `n`.
fn change(tree: &mut Tree, random: &mut impl FnMut(u64) -> u64) {
    const FOLDERS: [&str; 5] = ["", "d/", "e/", "d/x/", "g/"];
    for _ in 0..=random(3) {
        let path = format!(
            "{}{}",
            FOLDERS[random(5) as usize],
            ["a", "b", "c"][random(3) as usize]
        );
        let files: Vec<String> = tree.keys().cloned().collect();
        let Some(file) = files.get(random(files.len().max(1) as u64) as usize) else {
            tree.insert(path, (0..12).map(|_| random(u64::MAX)).collect());
            continue;
        };
        match random(8) {
            0..=2 => {
                let lines = tree.get_mut(file).unwrap();
                let line = random(lines.len() as u64) as usize;
                lines[line] = random(u64::MAX);
            }
            3 => {
                tree.insert(path, (0..12).map(|_| random(u64::MAX)).collect());
            }
            4 => {
                tree.remove(file);
            }
            5 | 6 => {
                let lines = tree.remove(file).unwrap();
                tree.insert(path, lines);
            }
            _ => {
                let [from, to] = [1 + random(4), random(5)].map(|i| FOLDERS[i as usize]);
                let moved: Vec<_> = files
                    .iter()
                    .filter_map(|f| Some((f, f.strip_prefix(from)?)))
                    .collect();
                for (file, rest) in moved {
                    let lines = tree.remove(file).unwrap();
                    tree.insert(format!("{to}{rest}"), lines);
                }
            }
        }
    }
}

/// Over random trees, what git itself says of the three merges: `late`, which left the main branch
/// after `early`, has no part in a conflict of the two on a file it never touched, whose versions
/// are those of `early`'s conflict with the main branch alone; and it has one in every other.
#[test]
fn whose_a_conflict_is_agrees_with_git() {
    let cases = 40;
    let w = World::new(&["one"]);
    assert_eq!(w.run(), []);
    let mut seed: u64 = 37;
    let mut random = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) % n
    };
    // Four commits each: where `early` left, the main branch then `late` on it, and `early`.
    let mut import = String::new();
    let mut commit = |name: String, from: Option<String>, tree: &Tree| {
        import += &format!("commit refs/heads/{name}\ncommitter a <a@a> 1 +0000\ndata 0\n");
        if let Some(from) = from {
            import += &format!("from refs/heads/{from}\n");
        }
        import += "deleteall\n";
        for (path, lines) in tree {
            let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
            import += &format!("M 100644 inline {path}\ndata {}\n{text}\n", text.len());
        }
    };
    let mut trees = Vec::new();
    for case in 0..cases {
        let mut base = Tree::new();
        (0..3).for_each(|_| change(&mut base, &mut random));
        let (mut early, mut main) = (base.clone(), base.clone());
        change(&mut early, &mut random);
        change(&mut main, &mut random);
        let mut late = main.clone();
        change(&mut late, &mut random);
        commit(format!("b{case}"), None, &base);
        commit(format!("m{case}"), Some(format!("b{case}")), &main);
        commit(format!("e{case}"), Some(format!("b{case}")), &early);
        commit(format!("l{case}"), Some(format!("m{case}")), &late);
        trees.push([early, late]);
    }
    let repo = w.at("repo");
    let import = git::output_with(&repo, &["fast-import", "--quiet"], import.as_bytes());
    import.unwrap();
    let store = w.kept(|kept| kept.store.clone().unwrap());
    let store = Store { dir: store };
    new_merged_objects(&store).unwrap();
    let runner = Run {
        store: &store,
        limits: &LIMITS,
        until: Instant::now() + Duration::from_secs(600),
        stopped: &AtomicBool::new(false),
    };
    let (mut brought, mut own, mut clean) = (0, 0, 0);
    for (case, trees) in trees.iter().enumerate() {
        let [main, early, late] = ["m", "e", "l"].map(|name| {
            let name = format!("refs/heads/{name}{case}");
            let id = git::output(&repo, &["rev-parse", &name], &[0]).unwrap();
            let id = String::from_utf8(id).unwrap().trim().to_owned();
            Tip {
                head: id.clone(),
                commit: id,
                dirty: Vec::new(),
                marks: None,
            }
        });
        let bases = &mut HashMap::new();
        let [of_early, of_late] = [&early, &late].map(|side| {
            let since = runner.since(bases, &main, side, &mut None);
            since.unwrap().unwrap()
        });
        // The one listed first is either.
        let turned = case % 2 == 1;
        let git = |other: &Tip| {
            let [one, other] = if turned {
                [other, &early]
            } else {
                [&early, other]
            };
            runner
                .merge(&one.commit, &other.commit, &Vec::new())
                .unwrap()
        };
        let with_main = git(&main);
        // What is not merged with the main branch does not conflict with it.
        assert!(of_early.main != Ok(None) || with_main.is_none(), "{case}");
        let of_main = |file: &Conflict| {
            let same = with_main.iter().flatten().any(|other| other == file);
            same && of_late.diff.change(&file.path).is_none()
        };
        let Some(files) = git(&late) else {
            clean += 1;
            continue;
        };
        let suspected = of_early.suspects(&of_late) && of_late.suspects(&of_early);
        assert!(suspected || files.iter().all(of_main), "{case}: {files:?}");
        let (one, other) = ((&early, &of_early), (&late, &of_late));
        let (one, other) = if turned { (other, one) } else { (one, other) };
        let pair = runner.pair(bases, (one.0, Some(one.1)), other).unwrap();
        let Merge::Found(found, large) = &pair else {
            panic!("{case}: {pair:?}");
        };
        assert_eq!((found.all, large.all), (files.len(), 0), "{case}");
        let side = usize::from(turned);
        assert!(found.alone[1 - side].is_empty(), "{case}");
        for file in &files {
            let alone = found.alone[side].contains(&hashed(&file.path));
            assert_eq!(alone, of_main(file), "{case}: {file:?}");
            *if alone { &mut brought } else { &mut own } += 1;
        }
        // Each is told whether it has the file.
        for name in &found.names {
            let path = String::from_utf8(name.path.clone()).unwrap();
            let [early, late] = trees.each_ref().map(|tree| !tree.contains_key(&path));
            let lacks = if turned { [late, early] } else { [early, late] };
            assert_eq!(name.lacks, lacks, "{case}: {path}");
        }
    }
    let enough = cases / 10;
    assert!(brought > enough && own > enough && clean > enough);
}

/// The sizes of the files of the worktree `name`, its `.git` left out.
fn files_of(w: &World, name: &str) -> BTreeMap<PathBuf, u64> {
    let mut files = files(&w.at(name));
    files.retain(|path, _| !path.ends_with(".git"));
    let size = |(path, (bytes, _)): (PathBuf, (Vec<u8>, _))| (path, bytes.len() as u64);
    files.into_iter().map(size).collect()
}

#[test]
fn a_large_file_renamed_is_not_merged_under_its_new_name() {
    let mut w = World::new(&["one", "two"]);
    w.radar.limits.file = 15;
    std::fs::rename(w.at("one/a"), w.at("one/new")).unwrap();
    w.write("one", "new", &edited(1, "one"));
    w.write("two", "a", &edited(8, "two"));
    // They would merge: git says so only when it is told not to, of the new name.
    assert_eq!(w.found(), ["one: two{new}", "two: one{new!}"]);
    // A name with a line's end, which no rule can have.
    std::fs::rename(w.at("one/new"), w.at("one/new\n")).unwrap();
    w.changed("one");
    assert_eq!(w.found(), ["one: ?1 size", "two: ?1 size"]);
    // It is merged when it is not too large.
    w.radar.limits.file = LIMITS.file;
    w.changed("one");
    w.write("one", "new\n", &edited(1, "ONE"));
    assert_eq!(w.found(), [""; 0]);
}

#[test]
fn a_large_file_in_a_folder_the_other_renamed_is_not_compared() {
    let mut w = World::new(&["one", "two"]);
    for file in ["x", "y"] {
        w.write("repo", &format!("old/{file}"), &file.repeat(9));
    }
    w.commit("repo");
    for name in ["one", "two"] {
        run(&w.at(name), &["reset", "-q", "--hard", "main"]);
    }
    std::fs::rename(w.at("one/old"), w.at("one/new")).unwrap();
    w.write("two", "old/added", &"1".repeat(20));
    w.radar.limits.file = 20;
    let told = ["one: two[new/added!]", "two: one[new/added!]"];
    assert_eq!(w.found(), told);
    w.radar.limits.file = 19;
    ["one", "two"].iter().for_each(|name| w.changed(name));
    w.write("two", "old/added", &"2".repeat(20));
    assert_eq!(w.found(), ["one: ?1 size", "two: ?1 size"]);
    // Nor when it is another file that is large, as nobody can tell which it is then.
    w.radar.limits.file = 15;
    w.write("two", "old/added", "small");
    w.write("one", "a", &edited(1, "one"));
    w.write("two", "a", &edited(1, "two"));
    ["one", "two"].iter().for_each(|name| w.changed(name));
    assert_eq!(w.run(), []);
    assert_eq!(w.report(), ["one: ?1 size", "two: ?1 size"]);
    // Something is left of the folder: git moves nothing out of it.
    w.write("one", "old/x", &"x".repeat(9));
    w.changed("one");
    assert_eq!(w.found(), ["one: two{a}", "two: one{a}"]);
}

#[test]
fn the_attributes_git_would_read_have_a_bound_and_no_marker_is_long() {
    let mut w = World::new(&["one", "two"]);
    // A conflict's markers as long as that would take 100 MB at least.
    let marker = "* conflict-marker-size=99999999\n";
    w.write("repo", "d/.gitattributes", marker);
    w.write("repo", ".gitattributes", "b merge=union\n");
    w.write("repo", "d/a", TEXT);
    // Not on the way of what git merges.
    for folder in ["e", "f"] {
        w.write(
            "repo",
            &format!("{folder}/.gitattributes"),
            &"#".repeat(999),
        );
        w.write("repo", &format!("{folder}/x"), "x\n");
    }
    w.commit("repo");
    for name in ["one", "two"] {
        run(&w.at(name), &["reset", "-q", "--hard", "main"]);
        w.write(name, "d/a", &edited(1, name));
        w.write(name, "b", &edited(1, name));
    }
    w.write("one", "e/x", "one\n");
    w.write("two", "f/x", "two\n");
    w.radar.limits.memory = 64 << 20;
    let all = (marker.len() + "b merge=union\n".len()) as u64;
    w.radar.limits.attributes = all;
    assert_eq!(w.found(), ["one: two[d/a]", "two: one[d/a]"]);
    w.radar.limits.attributes = all - 1;
    w.write("one", "d/a", &edited(1, "one again"));
    w.changed("one");
    assert_eq!(w.found(), ["one: ?1 size", "two: ?1 size"]);
    // A folder no line can name.
    w.radar.limits.attributes = LIMITS.attributes;
    w.write("one", "d\nd/x", "x");
    w.changed("one");
    assert_eq!(w.run(), []);
    std::fs::remove_dir_all(w.at("one/d\nd")).unwrap();
    w.changed("one");
    assert_eq!(w.found(), ["one: two[d/a]", "two: one[d/a]"]);
}

#[test]
fn a_git_that_needs_too_much_memory_is_stopped_and_not_tried_again() {
    let mut w = World::new(&["one", "two"]);
    // Short lines, some 100 bytes of git's memory each: far past the limit, and for long enough
    // to be seen on any machine.
    let lines = |by: usize| -> String { (0..1_000_000).map(|i| format!("{}\n", i % by)).collect() };
    w.write("repo", "large", &lines(97));
    w.commit("repo");
    for (name, by) in [("one", 89), ("two", 83)] {
        run(&w.at(name), &["reset", "-q", "--hard", "main"]);
        w.write(name, "large", &lines(by));
        w.commit(name);
        w.write(name, "a", &edited(1, name));
        w.commit(name);
    }
    w.radar.limits.file = 1 << 30;
    w.radar.limits.memory = 48 << 20;
    assert_eq!(w.found(), ["one: ?1 size", "two: ?1 size"]);
    // Not tried again until one of them changes.
    assert!(!w.unfinished());
    let git = fake::on("merge-tree", Act::Hang);
    lock(&w.radar.changed).look = true;
    assert_eq!(w.run(), []);
    assert!(git.pids("hung").is_empty());
    drop(git);
    w.write("one", "a", &edited(1, "one again"));
    w.changed("one");
    // The limit of the file is enough to tell it apart.
    w.radar.limits.file = LIMITS.file;
    assert_eq!(
        w.found(),
        ["one: two[a] two{large}", "two: one[a] one{large}"]
    );
}

#[test]
fn what_the_main_branch_brought_is_told_of_it_whatever_else_was_added_or_deleted() {
    let mut w = World::new(&["one"]);
    w.write("repo", "docs/old", "old\n");
    w.commit("repo");
    run(&w.at("one"), &["reset", "-q", "--hard", "main"]);
    w.write("one", "a", &edited(1, "one"));
    w.write("one", "src/new", "one\n");
    w.write("repo", "a", &edited(1, "main"));
    std::fs::remove_file(w.at("repo/docs/old")).unwrap();
    w.write("repo", "lib/new", "new\n");
    w.commit("repo");
    // Two never touched `a`: it has the main branch's.
    w.add("two");
    w.write("two", "lib/two", "two\n");
    assert_eq!(w.found(), ["one: main[a]"]);
    // Nor are they counted past the files that are named.
    w.radar.limits.files = 1;
    for file in ["x", "y", "z"] {
        w.write("repo", file, "main\n");
        w.write("one", file, "one\n");
    }
    w.write("one", "b", &edited(1, "one"));
    w.write("repo", "b", &edited(1, "main"));
    w.commit("repo");
    run(&w.at("two"), &["merge", "-q", "main"]);
    w.write("two", "c", "two\n");
    w.write("one", "c", "one\n");
    ["repo", "one", "two"]
        .iter()
        .for_each(|name| w.changed(name));
    // Those one added too: two has the main branch's.
    assert_eq!(w.found(), ["one: main[a+4] two[c]", "two: one[c]"]);
}

#[test]
fn a_diff_tells_each_files_sizes_and_which_may_be_renamed() {
    let w = World::new(&["one"]);
    for (file, size) in [("same", 100), ("edited", 200), ("gone", 300)] {
        w.write("repo", file, &file.repeat(size));
    }
    // Two of one content, of which one is renamed; two that are new, of one deleted.
    for (file, text) in [("twin1", "twin"), ("twin2", "twin"), ("pair", "a pair")] {
        w.write("repo", file, text);
    }
    w.commit("repo");
    let from = w.at("repo");
    std::fs::rename(from.join("same"), from.join("new name")).unwrap();
    std::fs::remove_file(from.join("gone")).unwrap();
    std::fs::remove_file(from.join("twin1")).unwrap();
    std::fs::rename(from.join("twin2"), from.join("twin3")).unwrap();
    std::fs::rename(from.join("pair"), from.join("pair1")).unwrap();
    w.write("repo", "pair2", "a pair");
    w.write("repo", "edited", "short");
    w.write("repo", "added", "1234567");
    let link = format!("160000,{},link", "1".repeat(40));
    w.commit("repo");
    run(&from, &["update-index", "--add", "--cacheinfo", &link]);
    run(&from, &["commit", "-q", "-m", "link"]);
    assert_eq!(w.run(), []);
    let run = Run {
        store: &Store {
            dir: w.kept(|kept| kept.store.clone().unwrap()),
        },
        limits: &LIMITS,
        until: Instant::now() + LIMITS.budget,
        stopped: &AtomicBool::new(false),
    };
    let id = |of: &str| text(&git::output(&from, &["rev-parse", of], &[0]).unwrap());
    let (was, now) = (id("main~2"), id("main"));
    let found = |from: &str, to: &str| {
        let diff = run.diff(from, to, 99).unwrap();
        let changes = diff.changes.iter().map(|c| {
            let path = String::from_utf8(c.path.clone()).unwrap();
            (path, c.was, c.now, c.read)
        });
        changes.collect::<Vec<_>>()
    };
    let expected = [
        ("added", None, Some(7), true),
        ("edited", Some(1200), Some(5), false),
        ("gone", Some(1200), None, true),
        ("link", None, Some(0), false),
        ("new name", None, Some(400), false),
        ("pair", Some(6), None, false),
        ("pair1", None, Some(6), false),
        ("pair2", None, Some(6), true),
        ("same", Some(400), None, false),
        ("twin1", Some(4), None, false),
        ("twin2", Some(4), None, true),
        ("twin3", None, Some(4), false),
    ];
    assert_eq!(
        found(&was, &now),
        expected.map(|(p, a, b, c)| (p.to_owned(), a, b, c))
    );
    let link = found(&now, &was).into_iter().find(|c| c.0 == "link");
    assert_eq!(link, Some(("link".to_owned(), Some(0), None, false)));
    // One commit is no diff, and no git.
    let git = fake::on("-C", Act::Hang);
    assert_eq!(found(&now, &now), []);
    assert!(git.pids("hung").is_empty());
}

#[test]
fn uncommitted_work_is_summed_before_any_of_it_is_written() {
    let mut w = World::new(&["one", "two"]);
    w.write("one", "a", &edited(1, "one"));
    w.write("one", "large", "0123456789");
    let bytes = edited(1, "one").len() as u64 + 10;
    w.radar.limits.uncommitted = bytes - 1;
    let found = ["one: ?2 size", "two: ?1 size"];
    assert_eq!(w.found(), found);
    assert_eq!(w.objects(), 0);
    // Not tried again until it changes.
    assert!(!w.unfinished());
    w.radar.limits.uncommitted = bytes;
    w.changed("one");
    assert_eq!(w.found(), [""; 0]);
    let at = w.path("one");
    // What git wrote for them counts, listings of folders included.
    let of = |w: &World| w.kept(|kept| kept.sides[&at].bytes);
    let written = of(&w);
    let store = w.kept(|kept| kept.store.clone().unwrap());
    let alternates = store.join("store.git/objects/info/alternates");
    let alternates = std::fs::metadata(alternates).unwrap().len();
    assert_eq!(written, Store { dir: store }.size() - alternates);
    assert!(written > bytes);
    // What all of them hold counts too: the others', not its own of before.
    w.radar.limits.all_uncommitted = written + 3;
    w.write("two", "a", "1234");
    w.changed("two");
    assert_eq!(w.found(), ["one: ?1 size", "two: ?2 size"]);
    w.write("two", "a", "123");
    w.changed("two");
    assert_eq!(w.found(), ["one: two[a]", "two: one[a]"]);
    // Read again as it was, git has all of it already: what it holds counts still.
    w.changed("one");
    assert_eq!(w.run(), []);
    assert_eq!(of(&w), bytes);
}

#[test]
fn too_much_to_compare_is_said() {
    let mut w = World::new(&["one", "two"]);
    for file in ["a", "b", "c"] {
        w.write("one", file, &edited(1, "one"));
        w.write("two", file, &edited(1, "two"));
    }
    let all = ["one: two[a b c]", "two: one[a b c]"];
    w.radar.limits.changed = 3;
    assert_eq!(w.found(), all);
    ["one", "two"].iter().for_each(|name| w.changed(name));
    w.kept(Kept::forget);
    // A listing, then uncommitted files, committed ones and commits.
    w.radar.limits.output = 100;
    assert_eq!(w.found(), ["one: ?2 many", "two: ?2 many"]);
    ["one", "two"].iter().for_each(|name| w.changed(name));
    w.radar.limits.output = LIMITS.output;
    w.radar.limits.changed = 2;
    let many = ["one: ?2 many", "two: ?2 many"];
    assert_eq!(w.run(), []);
    assert_eq!(w.report(), many);
    assert_eq!(w.objects(), 0);
    ["one", "two"].iter().for_each(|name| w.commit(name));
    ["one", "two"].iter().for_each(|name| w.changed(name));
    assert_eq!(w.run(), []);
    assert_eq!(w.report(), many);
    w.radar.limits.changed = 3;
    ["one", "two"].iter().for_each(|name| w.changed(name));
    w.commit("repo");
    w.changed("repo");
    assert_eq!(w.found(), all);
    (0..3).for_each(|_| w.commit("one"));
    w.changed("one");
    assert_eq!(w.found(), ["one: ?2 many", "two: ?1 many"]);
    run(&w.at("one"), &["reset", "-q", "--hard", "HEAD~1"]);
    w.changed("one");
    assert_eq!(w.found(), all);
}

#[test]
fn the_names_kept_have_a_bound() {
    let mut w = World::new(&["one", "two"]);
    for name in ["one", "two"] {
        w.write(name, "a", &edited(1, name));
    }
    assert_eq!(w.found(), ["one: two[a]", "two: one[a]"]);
    // Each side's uncommitted file and changed file, and the conflict's; the paths' hashes.
    let all = 5 * (1 + NAME) + 2 * HASH;
    assert_eq!(w.kept(|kept| kept.held()), all);
    let again = |w: &World| {
        w.kept(Kept::forget);
        w.changed("one");
        w.run();
        w.report()
    };
    w.radar.limits.names = all;
    assert_eq!(again(&w), ["one: two[a]", "two: one[a]"]);
    // The conflict's names go first: it is still told, and how many files.
    w.radar.limits.names = all - 1;
    assert_eq!(again(&w), ["one: two[+1]", "two: one[+1]"]);
    assert_eq!(w.kept(|kept| kept.held()), all - 1 - NAME);
    // Then what a side changed, then what it holds uncommitted.
    w.radar.limits.names = 3 * (1 + NAME) + HASH;
    let found = again(&w);
    assert!(found.iter().any(|w| w.ends_with("?2 many")), "{found:?}");
    assert!(w.kept(|kept| kept.held()) <= 3 * (1 + NAME) + HASH);
    w.radar.limits.names = 0;
    assert_eq!(again(&w), ["one: ?2 many", "two: ?2 many"]);
    assert_eq!(w.kept(|kept| kept.held()), 0);
}

#[test]
fn the_shared_commits_kept_have_a_bound() {
    let w = World::new(&["one", "two"]);
    for name in ["one", "two"] {
        w.write(name, name, name);
        w.commit(name);
    }
    assert_eq!(w.run(), []);
    let bases = |w: &World| w.kept(|kept| kept.bases.len());
    let asked = bases(&w);
    assert_eq!(asked, 2);
    let fill = |to: usize| {
        w.kept(|kept| {
            kept.bases.clear();
            let filler = (0..to).map(|i| (pair("x", &i.to_string()), Base::Unrelated));
            kept.bases.extend(filler);
        });
        w.commit("one");
        w.changed("one");
        w.run();
        bases(&w)
    };
    assert_eq!(fill(BASES - 1), BASES);
    assert_eq!(fill(BASES), 1);
}

#[test]
fn repositories_and_worktrees_inside_the_main_one_are_none_of_its_files() {
    let mut w = World::new(&["one"]);
    // One git knows, not ignored; a repository without a commit; one with.
    let inside = w.at("repo/.claude/worktrees/two");
    let path = inside.display().to_string();
    run(
        &w.at("repo"),
        &["worktree", "add", "-q", "-b", "two", &path],
    );
    let mut two = worktree(&inside, Some("two"), false);
    two.name = "two".into();
    w.project.worktrees.push(two);
    for name in ["empty", "clone"] {
        let dir = w.at("repo").join(name);
        std::fs::create_dir(&dir).unwrap();
        run(&dir, &["init", "-q", "-b", "main"]);
    }
    commit(&w.at("repo/clone"), "x");
    std::fs::write(inside.join("a"), edited(1, "two")).unwrap();
    w.write("one", "a", &edited(1, "one"));
    assert_eq!(w.found(), ["one: two[a]", "two: one[a]"]);
    // A commit in one of them changes nothing of the main branch.
    let root = w.path("repo");
    let main = w.kept(|kept| kept.sides[&root].tip().unwrap().clone());
    assert_eq!(main.commit, main.head);
    assert_eq!(main.dirty, [b""; 0]);
}

#[test]
fn a_worktree_is_written_as_git_would_add_it() {
    let w = World::new(&["one"]);
    let one = w.at("one");
    for file in ["gone", "file", "dir/x", "link", "mode", "staged"] {
        w.write("one", file, file);
    }
    w.commit("one");
    let head = text(&git::output(&one, &["rev-parse", "HEAD"], &[0]).unwrap());
    std::fs::remove_file(one.join("gone")).unwrap();
    // A file becomes a folder, a folder a link, a link's name an odd one's.
    std::fs::remove_file(one.join("file")).unwrap();
    w.write("one", "file/x", "in a folder");
    std::fs::remove_dir_all(one.join("dir")).unwrap();
    std::os::unix::fs::symlink("nowhere", one.join("dir")).unwrap();
    w.write("one", "new\nline \u{e9}\t", "odd");
    w.write("one", "staged", "staged again");
    w.write("one", "only staged", "x");
    run(&one, &["add", "staged", "only staged"]);
    w.write("one", "staged", "and changed");
    w.write("one", "x.log", "ignored");
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(one.join("mode"), mode).unwrap();
    assert_eq!(w.run(), []);
    let path = w.path("one");
    let tip = w.kept(|kept| kept.sides[&path].tip().unwrap().clone());
    assert_eq!(tip.head, head);
    let store = w.kept(|kept| kept.store.clone().unwrap()).join("store.git");
    let shown = |of: &str| text(&git::output(&store, &["rev-parse", of], &[0]).unwrap());
    let (written, parent) = (
        shown(&format!("{}^{{tree}}", tip.commit)),
        shown(&format!("{}^", tip.commit)),
    );
    assert_eq!(parent, head);
    // Git's own word on it.
    run(&one, &["add", "-A"]);
    let tree = text(&git::output(&one, &["write-tree"], &[0]).unwrap());
    assert_eq!(written, tree);
}

#[test]
fn what_a_bound_left_out_is_said_not_to_be_checked_and_goes_on_in_the_next_run() {
    let mut w = World::new(&["one", "two", "three"]);
    for name in ["one", "two", "three"] {
        w.write(name, "a", &edited(1, name));
    }
    w.radar.limits.pairs = 2;
    let first = [
        "one: two[a] three[a]",
        "two: one[a] ?1 waiting",
        "three: one[a] ?1 waiting",
    ];
    assert_eq!(w.found(), first);
    // Another run is to follow, once the repository rested.
    let rests = w.kept(|kept| kept.rests);
    assert_eq!(
        w.at_once(),
        Ran {
            news: vec![],
            next: rests
        }
    );
    assert!(rests.unwrap() >= w.now.get() + REST);
    let all = [
        "one: two[a] three[a]",
        "two: one[a] three[a]",
        "three: one[a] two[a]",
    ];
    assert_eq!(w.found(), all);
    assert!(!w.unfinished());
    assert_eq!(w.at_once(), Ran::default());
    assert_eq!(w.run(), []);
    // At most so many worktrees, the main one always, wherever it is listed.
    w.project.worktrees.rotate_left(1);
    w.radar.limits.sides = 3;
    let cut = [
        "one: two[a] ?1 many",
        "two: one[a] ?1 many",
        "three: ?3 many",
    ];
    assert_eq!(w.found(), cut);
}

#[test]
fn every_pair_has_its_turn_while_all_of_them_change() {
    let names = ["one", "two", "three", "four", "five"];
    let mut w = World::new(&names);
    w.radar.limits.pairs = 3;
    let edit = |w: &World, round: usize| {
        for name in names {
            w.write(name, "a", &edited(1, &format!("{name} {round}")));
            w.changed(name);
        }
    };
    let mut answered = HashSet::new();
    for round in 0..4 {
        edit(&w, round);
        assert_eq!(w.found().len(), 5);
        let turn = w.kept(|kept| kept.turn);
        // Those of this run, but for those that cannot conflict.
        let last = w.kept(|kept| {
            let last = kept.answers.iter().filter(|(_, a)| a.at + 3 > turn);
            let last = last.filter(|(key, _)| key.0 != MAIN);
            last.map(|(key, _)| key.clone()).collect::<Vec<_>>()
        });
        assert_eq!(last.len(), 3);
        answered.extend(last);
    }
    // Ten pairs, three a run.
    assert_eq!(answered.len(), 10);
    // Each was told since, most of them as they were before the last change.
    let report = w.report();
    assert!(report.iter().all(|w| w.matches("[a]").count() == 4));
    assert_eq!(report.iter().flat_map(|w| w.matches('~')).count(), 2 * 7);
}

#[test]
fn a_reports_files_are_counted_past_what_a_message_holds() {
    let mut w = World::new(&["one", "two", "three"]);
    for name in ["one", "two", "three"] {
        for file in ["a", "b", "c"] {
            w.write(name, file, &edited(1, name));
        }
    }
    w.radar.limits.files = 2;
    let found = w.found();
    assert_eq!(found[0], "one: two[a b+1] three[a b+1]");
    let size = |entry: &ConflictWith| serde_json::to_vec(entry).unwrap().len();
    let mut entry = w.kept(|kept| kept.report[0].with[0].clone());
    let whole = size(&entry);
    (entry.files, entry.more) = (Vec::new(), 3);
    let bare = size(&entry);
    // Room for one with its files, then for one without; then none is told, not as if clean.
    w.radar.limits.report = whole;
    w.changed("one");
    let found = ["one: two[a b+1] ?1 many", "two: ?2 many", "three: ?2 many"];
    assert_eq!(w.found(), found);
    w.radar.limits.report = whole - 1;
    w.changed("one");
    assert_eq!(w.found()[0], "one: two[+3] ?1 many");
    w.radar.limits.report = bare - 1;
    w.changed("one");
    assert_eq!(
        w.found(),
        ["one: ?2 many", "two: ?2 many", "three: ?2 many"]
    );
}

#[test]
fn a_run_out_of_time_or_stopped_goes_on_later() {
    let mut w = World::new(&["one", "two"]);
    for name in ["one", "two"] {
        w.write(name, "a", &edited(1, name));
    }
    w.radar.limits.budget = Duration::ZERO;
    let waiting = ["one: ?2 waiting", "two: ?2 waiting"];
    assert_eq!(w.found(), waiting);
    assert!(w.unfinished() && w.kept(|kept| kept.sides.is_empty()));
    w.radar.limits.budget = LIMITS.budget;
    // None is read in the merges' time.
    w.radar.limits.reads = Duration::ZERO;
    assert_eq!(w.run(), []);
    assert!(w.unfinished() && w.kept(|kept| kept.sides.is_empty()));
    w.radar.limits.reads = LIMITS.reads;
    let all = ["one: two[a]", "two: one[a]"];
    assert_eq!(w.found(), all);
    // What was known is told as an old one until it is done again.
    w.radar.stop();
    w.changed("one");
    assert_eq!(w.found(), ["one: two~[a] ?1 waiting", "two: one~[a]"]);
    w.radar.stopped.store(false, Ordering::SeqCst);
    assert_eq!(w.found(), all);
}

/// Runs with the git calls naming `word` cut by the run's end; whether one was.
fn cut(w: &mut World, word: &str) -> bool {
    w.radar.limits.budget = Duration::from_secs(5);
    let git = fake::on(word, Act::Hang);
    w.run();
    w.radar.limits.budget = LIMITS.budget;
    !git.pids("hung").is_empty()
}

#[test]
fn a_read_the_runs_end_cut_is_kept_as_nothing() {
    let mut w = World::new(&["one", "two"]);
    for name in ["one", "two"] {
        w.write(name, "a", &edited(1, name));
    }
    let all = ["one: two[a]", "two: one[a]"];
    assert_eq!(w.found(), all);
    let one = w.path("one");
    let side = |w: &World| w.kept(|kept| kept.sides[&one].clone());
    let before = side(&w);
    // The main worktree is clean, and read first: one's is not the first call to be cut.
    let status = WorktreeStatus {
        changes: 0,
        added: 0,
        removed: 0,
        ahead: None,
        behind: None,
        merged: false,
        last_commit_ms: 0,
    };
    let clean = |w: &World| w.radar.noted(&w.path("repo"), &Some(status.clone()));
    clean(&w);
    w.write("one", "a", &edited(1, "one again"));
    w.changed("one");
    assert!(cut(&mut w, "status"));
    assert_eq!(w.report(), ["one: two~[a] ?1 waiting", "two: one~[a]"]);
    assert_eq!(side(&w).read, before.read);
    assert!(side(&w).at > before.at && w.unfinished());
    // Read in the next run, with no other change.
    assert_eq!(w.found(), all);
    assert_ne!(side(&w).read, before.read);
    // One never read is waiting, not failed.
    w.add("three");
    w.write("three", "a", &edited(1, "three"));
    w.changed("three");
    lock(&w.radar.changed).status.clear();
    clean(&w);
    assert!(cut(&mut w, "status"));
    let three = w.path("three");
    let read = w.kept(|kept| kept.sides[&three].read.clone());
    assert_eq!(read, Read::Not(NotCompared::Waiting));
    assert_eq!(w.report()[2], "three: ?3 waiting");
    assert_eq!(w.found().len(), 3);
    // One that had the whole run is not tried for ever.
    w.changed("one");
    assert!(cut(&mut w, "status"));
    assert_eq!(side(&w).read, Read::Not(NotCompared::Failed));
    assert!(!w.unfinished());
    assert_eq!(w.report()[0], "one: ?3 failed");
}

#[test]
fn a_fork_or_a_merge_the_runs_end_cut_is_tried_again() {
    let mut w = World::new(&["one", "two", "three"]);
    for name in ["one", "two"] {
        w.write(name, "a", &edited(1, name));
        w.commit(name);
    }
    assert!(cut(&mut w, "merge-tree"));
    let (one, two) = ("one: ?1 waiting", "two: ?1 waiting");
    assert_eq!(w.report(), [one, two]);
    assert!(w.unfinished());
    let all = ["one: two[a]", "two: one[a]"];
    assert_eq!(w.found(), all);
    w.write("one", "a", &edited(1, "one again"));
    w.commit("one");
    w.changed("one");
    assert!(cut(&mut w, "merge-base"));
    assert_eq!(w.report()[0], "one: two~[a] ?2 waiting");
    assert!(w.unfinished());
    assert_eq!(w.found(), all);
    // A merge that had the whole run is not compared, nor tried again.
    let key = pair(&w.path("one"), &w.path("two"));
    let again = |kept: &mut Kept| {
        kept.answers.remove(&key);
        kept.pending.insert(key.clone(), 0);
    };
    w.kept(again);
    assert!(cut(&mut w, "merge-tree"));
    assert_eq!(w.report(), ["one: ?1 failed", "two: ?1 failed"]);
    assert!(!w.unfinished());
}

#[test]
fn a_side_whose_weighing_the_runs_end_cut_is_worked_out_again() {
    let mut w = World::new(&["one"]);
    for name in ["repo", "one"] {
        w.write(name, "a", &edited(1, name));
    }
    w.commit("repo");
    w.radar.limits.budget = Duration::from_secs(5);
    // The sizes of what each of the two changed, then the weighing's.
    let calls = tempfile::NamedTempFile::new().unwrap();
    let calls = calls.path().display();
    let third = format!("echo >> '{calls}'; [ $(wc -l < '{calls}') -lt 3 ] || exec sleep 30");
    let git = fake::before("cat-file", &third);
    assert_eq!(w.found(), ["one: ?1 waiting"]);
    assert!(w.unfinished());
    let one = w.path("one");
    assert!(w.kept(|kept| kept.sides[&one].fork.is_none()));
    drop(git);
    w.radar.limits.budget = LIMITS.budget;
    assert_eq!(w.found(), ["one: main[a]"]);
}

#[test]
fn a_conflict_of_two_that_share_commits_is_theirs_and_the_main_branchs() {
    let mut w = World::new(&["one", "two"]);
    w.write("one", "a", &edited(1, "shared"));
    w.commit("one");
    run(&w.at("two"), &["reset", "-q", "--hard", "one"]);
    w.write("one", "a", &edited(1, "one"));
    // As the main branch had it: seen from there, `two` changed nothing.
    w.write("two", "a", TEXT);
    w.write("repo", "a", &edited(1, "main"));
    w.commit("repo");
    let found = ["one: main[a] two[a]", "two: one[a]"];
    assert_eq!(w.found(), found);
    // A large file the main branch brought `three` is told of the main branch only.
    w.add("three");
    w.write("three", "c", "three\n");
    w.write("one", "c", "one\n");
    w.radar.limits.file = 15;
    for name in ["repo", "one", "two"] {
        w.write(name, "a", &edited(1, &format!("{name} again")));
        w.changed(name);
    }
    w.commit("repo");
    run(&w.at("three"), &["reset", "-q", "--hard", "main"]);
    w.changed("three");
    let found = [
        "one: three[c] main{a} two{a}",
        "two: main{a} one{a}",
        "three: one[c]",
    ];
    assert_eq!(w.found(), found);
}

#[test]
fn what_the_main_branch_brought_one_of_two_that_share_commits_is_told_of_both() {
    let w = World::new(&["one", "two"]);
    w.write("one", "b", &edited(1, "shared"));
    w.commit("one");
    run(&w.at("two"), &["reset", "-q", "--hard", "one"]);
    w.write("one", "a", &edited(1, "one"));
    w.write("repo", "a", &edited(1, "main"));
    w.commit("repo");
    run(&w.at("two"), &["merge", "-q", "--no-edit", "main"]);
    assert_eq!(w.found(), ["one: main[a] two[a]", "two: one[a]"]);
}

#[test]
fn sides_that_left_the_main_branch_at_different_commits_are_each_read_from_their_own() {
    let w = World::new(&["late", "early"]);
    w.write("repo", "a", &edited(1, "main"));
    w.commit("repo");
    run(&w.at("late"), &["reset", "-q", "--hard", "main"]);
    w.write("late", "b", "late\n");
    w.write("early", "a", &edited(1, "early"));
    // The main branch changed nothing since the one read first left it.
    assert_eq!(w.found(), ["early: main[a]"]);
}

#[test]
fn a_file_the_worktree_deleted_is_told_as_one_it_does_not_have() {
    let w = World::new(&["one", "two"]);
    std::fs::remove_file(w.at("one/a")).unwrap();
    w.write("two", "a", &edited(1, "two"));
    assert_eq!(w.found(), ["one: two[a!]", "two: one[a]"]);
}

#[test]
fn pairs_left_are_merged_less_often_while_nothing_changes() {
    let mut w = World::new(&["one", "two"]);
    for name in ["one", "two"] {
        w.write(name, "a", &edited(1, name));
    }
    w.radar.limits.pairs = 0;
    let waiting = ["one: ?1 waiting", "two: ?1 waiting"];
    assert_eq!(w.found(), waiting);
    let idle = |w: &World| w.kept(|kept| kept.idle);
    assert_eq!(idle(&w), 0);
    for runs in 1..=7 {
        assert_eq!(w.run(), []);
        assert_eq!(idle(&w), runs);
    }
    let rests = w.kept(|kept| kept.pairs_rest);
    assert!(rests.unwrap() >= w.now.get() + REST);
    // Theirs is the longer one: the repository's is over, and it is looked at meanwhile.
    w.radar.limits.pairs = LIMITS.pairs;
    let soon = |w: &World| w.kept(|kept| kept.rests = Some(w.now.get()));
    let later = Some(w.now.get() + Duration::from_secs(1000));
    w.kept(|kept| kept.pairs_rest = later);
    let nothing = Ran {
        news: Vec::new(),
        next: later,
    };
    soon(&w);
    assert_eq!(w.at_once(), nothing);
    lock(&w.radar.changed).look = true;
    assert_eq!(w.at_once(), nothing);
    assert_eq!(
        (w.report(), idle(&w)),
        (waiting.map(str::to_owned).into(), 7)
    );
    // A change is not kept waiting, and all is merged with it.
    w.changed("one");
    soon(&w);
    assert_eq!(w.at_once().next, None);
    let all = ["one: two[a]", "two: one[a]"];
    assert_eq!((w.report(), idle(&w)), (all.map(str::to_owned).into(), 0));
}

#[test]
fn a_pair_cut_is_the_next_one_unless_it_was_the_first() {
    let mut w = World::new(&["one", "two", "three"]);
    for name in ["one", "two", "three"] {
        w.write(name, "a", &edited(1, name));
        w.commit(name);
    }
    assert!(cut(&mut w, "merge-tree"));
    w.radar.limits.pairs = 2;
    // Of three, the first was tried: the two others are next.
    let found = [
        "one: three[a] ?1 waiting",
        "two: three[a] ?1 waiting",
        "three: one[a] two[a]",
    ];
    assert_eq!(w.found(), found);
    // One that was not the first, so had what was left of the run, is the next one.
    ["one", "two", "three"].iter().for_each(|name| {
        w.write(name, "a", &edited(1, &format!("{name} again")));
        w.commit(name);
        w.changed(name);
    });
    w.radar.limits.pairs = 0;
    w.run();
    let [one, two, three] = ["one", "two", "three"].map(|name| w.path(name));
    w.kept(|kept| {
        // One and two, then one and three, then two and three.
        kept.pending.insert(pair(&one, &two), 0);
        kept.pending.insert(pair(&one, &three), 1);
    });
    w.radar.limits.pairs = 3;
    let commit = w.kept(|kept| kept.sides[&three].tip().unwrap().commit.clone());
    assert!(cut(&mut w, &commit));
    let old = [
        "one: two[a] three~[a]",
        "two: one[a] three~[a]",
        "three: one~[a] two~[a]",
    ];
    assert_eq!(w.report(), old);
    w.radar.limits.pairs = 1;
    let next = [
        "one: two[a] three[a]",
        "two: one[a] three~[a]",
        "three: one[a] two~[a]",
    ];
    assert_eq!(w.found(), next);
}

#[test]
fn a_worktree_or_a_commit_git_cannot_read_is_not_compared_and_the_others_are() {
    let mut w = World::new(&["one", "two"]);
    for name in ["one", "two"] {
        w.write(name, "a", &edited(1, name));
    }
    w.list("nowhere", Some("nowhere"));
    let found = [
        "one: two[a] ?1 failed",
        "two: one[a] ?1 failed",
        "nowhere: ?3 failed",
    ];
    assert_eq!(w.found(), found);
    // Not tried again until it changes, though all are looked at.
    assert!(!w.unfinished());
    {
        lock(&w.radar.changed).look = true;
        let git = fake::on("-C", Act::Hang);
        assert_eq!(w.run(), []);
        assert!(git.pids("hung").is_empty());
    }
    // A commit git lost: where it left the main branch cannot be told.
    let path = w.path("one");
    w.kept(|kept| {
        if let Read::Commit(tip) = &mut kept.sides.get_mut(&path).unwrap().read {
            tip.commit = "1".repeat(40);
        }
        kept.pending.insert(pair(MAIN, &path), 0);
    });
    let found = ["one: ?3 failed", "two: ?2 failed", "nowhere: ?3 failed"];
    assert_eq!(w.found(), found);
    assert!(!w.unfinished());
    // The main one unread: nothing is compared.
    w.project.worktrees[0].path = w.path("nowhere2");
    let all = ["one: ?3 failed", "two: ?3 failed", "nowhere: ?3 failed"];
    assert_eq!(w.found(), all);
}

#[test]
fn a_repository_or_a_git_it_cannot_work_with_is_said() {
    let mut w = World::new(&["one", "two"]);
    for name in ["one", "two"] {
        w.write(name, "a", &edited(1, name));
    }
    w.radar.limits.git = (99, 0);
    assert_eq!(w.found(), ["one: ?2 git", "two: ?2 git"]);
    // Asked again at the next change only.
    assert!(!w.unfinished());
    // The first that can is asked.
    let git = git::output(&w.top, &["version"], &[0]).unwrap();
    w.radar.limits.git = version(&git);
    let nowhere = w.path("nowhere");
    let path = std::mem::replace(&mut w.project.path, nowhere);
    w.changed("one");
    assert_eq!(w.found(), ["one: ?2 failed", "two: ?2 failed"]);
    w.project.path = path;
    w.changed("one");
    assert_eq!(w.found(), ["one: two[a]", "two: one[a]"]);
    // Neither a group, nor a folder project, nor one with no worktree listed.
    for (group, folder) in [(true, false), (true, true), (false, true)] {
        (w.project.group, w.project.folder) = (group, folder);
        w.run();
        assert!(lock(&w.radar.repos).kept.is_empty());
    }
    (w.project.group, w.project.folder) = (false, false);
    let worktrees = std::mem::take(&mut w.project.worktrees);
    assert_eq!(w.run(), []);
    w.project.worktrees = worktrees;
    assert_eq!(w.found().len(), 2);
    w.project.worktrees.clear();
    assert_eq!(w.found(), [""; 0]);
}

#[test]
fn one_repository_is_compared_at_a_time_and_each_has_its_own_rest() {
    let (one, two) = (World::new(&["x", "y"]), World::new(&["x", "y"]));
    for w in [&one, &two] {
        w.write("x", "a", &edited(1, "x"));
        w.write("y", "a", &edited(1, "y"));
    }
    let projects = [one.project.clone(), two.project.clone()];
    let radar = &one.radar;
    let mut now = Instant::now();
    let told = |ran: &Ran| {
        ran.news
            .iter()
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>()
    };
    // All waiting at first, then the first's own.
    let ran = radar.run(&projects, now);
    let both = [one.project.id.clone(), two.project.id.clone()];
    assert_eq!(told(&ran), both);
    assert_eq!(ran.next, Some(now));
    let ran = radar.run(&projects, now);
    assert_eq!(told(&ran), std::slice::from_ref(&two.project.id));
    assert_eq!(ran.next, None);
    // While the first one rests, a change there waits and the other's does not.
    let touch = |w: &World| {
        w.write("x", "a", &edited(1, &format!("{:?}", w.now)));
        radar.touched(&w.path("x"));
    };
    let rests = |w: &World| lock(&radar.repos).kept[&w.project.id].rests.unwrap();
    now = rests(&two).max(rests(&one));
    lock(&radar.repos)
        .kept
        .get_mut(&one.project.id)
        .unwrap()
        .rests = Some(now + REST);
    [&one, &two].into_iter().for_each(touch);
    let ran = radar.run(&projects, now);
    assert_eq!(ran.next, Some(now + REST));
    let at = |w: &World| lock(&radar.repos).kept[&w.project.id].ran;
    assert_eq!((at(&one), at(&two)), (1, 3));
    // At the very end of its rest it is.
    let ran = radar.run(&projects, now + REST);
    assert_eq!((ran.next, at(&one)), (None, 4));
    // Of two that are ready, the one compared longest ago.
    [&one, &two].into_iter().for_each(touch);
    radar.run(&projects, now + Duration::from_secs(9999));
    assert_eq!((at(&one), at(&two)), (4, 5));
    // A worktree that is gone is told of no more, though its repository rests.
    let mut fewer = projects.clone();
    fewer[1].worktrees.pop();
    lock(&radar.repos)
        .kept
        .get_mut(&two.project.id)
        .unwrap()
        .rests = Some(now + Duration::from_secs(99_999));
    let ran = radar.run(&fewer, now + Duration::from_secs(9999));
    let two = ran.news.iter().find(|(id, _)| *id == two.project.id);
    assert_eq!(two, Some(&(two.unwrap().0.clone(), vec![])));
}

#[test]
fn a_store_goes_at_start_with_its_project_and_past_its_size() {
    let mut w = World::new(&["one", "two"]);
    for name in ["one", "two"] {
        w.write(name, "a", &edited(1, name));
    }
    // What an earlier service left.
    let left = w.at("hive/radar/left");
    std::fs::create_dir_all(&left).unwrap();
    assert_eq!(w.found().len(), 2);
    assert!(!left.exists());
    let store = |w: &World| w.kept(|kept| kept.store.clone());
    let dir = store(&w).unwrap();
    assert!(dir.is_dir());
    // What the merges wrote is not kept: a blob, a tree and a commit for each of the two.
    assert!(!dir.join("merged").exists());
    assert_eq!(w.objects(), 2 * 3);
    // No index is left in it, nor its lock.
    let entries = std::fs::read_dir(&dir).unwrap().flatten();
    let entries: Vec<_> = entries.map(|e| e.file_name()).collect();
    assert_eq!(entries.len(), 2, "{entries:?}");
    // Its project leaves the space: the apps are told, and it is all read again once back.
    let gone = || w.radar.run(&[], w.now.get()).news;
    assert_eq!(gone(), [(w.project.id.clone(), vec![])]);
    assert!(!dir.exists());
    assert_eq!(gone(), []);
    assert_eq!(w.found().len(), 2);
    // At its size exactly it stays.
    let at = Store {
        dir: store(&w).unwrap(),
    };
    w.radar.limits.store = at.size();
    w.changed("one");
    assert_eq!(w.run(), []);
    assert_eq!(store(&w), Some(dir.clone()));
    // Past its size it goes, what was found is told as an old one, and what went is read again.
    w.radar.limits.store = 1;
    w.write("one", "a", &edited(1, "one again"));
    w.changed("one");
    assert_eq!(
        w.found(),
        ["one: two~[a] ?1 waiting", "two: one~[a] ?1 waiting"]
    );
    assert!(!dir.exists());
    assert_eq!(store(&w), None);
    // The main one, which wrote nothing there, is still known.
    let sides: Vec<_> = w.kept(|kept| kept.sides.keys().cloned().collect());
    assert_eq!(sides, [w.path("repo")]);
    w.radar.limits.store = LIMITS.store;
    assert_eq!(w.found(), ["one: two[a]", "two: one[a]"]);
    assert!(!w.unfinished());
    // One that said nothing leaves without a word.
    run(&w.at("one"), &["checkout", "-q", "a"]);
    w.changed("one");
    assert_eq!(w.found(), [""; 0]);
    assert_eq!(w.radar.run(&[], w.now.get()), Ran::default());
}

#[test]
fn a_conflict_that_names_no_file_is_told() {
    let w = World::new(&["one", "two"]);
    for name in ["one", "two"] {
        w.write(name, "a", &edited(1, name));
    }
    assert_eq!(w.found().len(), 2);
    let key = pair(&w.path("one"), &w.path("two"));
    w.kept(|kept| {
        let merge = Merge::Found(Files::default(), Files::default());
        kept.answers.get_mut(&key).unwrap().merge = merge;
        kept.look = true;
    });
    assert_eq!(w.found(), ["one: two[]", "two: one[]"]);
}

/// A run under way ends before its folder is removed, and none makes it again.
#[test]
fn no_run_makes_the_radars_folder_again_once_hive_is_uninstalled() {
    let w = World::new(&["one", "two", "three"]);
    for name in ["one", "two", "three"] {
        w.write(name, "a", &edited(1, name));
    }
    let merging = w.top.join("merging");
    let what = format!("touch '{}'; sleep 0.5", merging.display());
    let git = fake::before("merge-tree", &what);
    let (radar, root) = (&w.radar, w.top.join("hive/radar"));
    std::thread::scope(|threads| {
        let left = threads.spawn(|| {
            let started = Instant::now();
            while !merging.exists() && started.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(5));
            }
            radar.leave();
            std::fs::remove_dir_all(&root).unwrap();
        });
        // Cut after its first merge.
        w.run();
        left.join().unwrap();
    });
    drop(git);
    assert!(merging.exists() && !root.exists());
    w.changed("one");
    assert_eq!(w.run(), []);
    assert!(!root.exists());
}

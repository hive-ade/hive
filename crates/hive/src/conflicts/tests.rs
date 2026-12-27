use super::*;
use crate::git::fake::{self, Act};
use crate::health::tests::{commit, run, worktree};
use std::collections::BTreeMap;

/// A repository at `<top>/repo` on `main`, its linked worktrees beside it, and a radar whose
/// folder is `<top>/hive/radar`.
struct World {
    _tmp: tempfile::TempDir,
    top: PathBuf,
    project: Project,
    radar: Radar,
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
        let old = SystemTime::now() - Duration::from_secs(3600 - content.len() as u64);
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

    fn run(&self) -> Vec<(String, Vec<WorktreeConflicts>)> {
        self.radar
            .run(std::slice::from_ref(&self.project), Instant::now())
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

/// The tip of a side that was read.
fn read_tip(read: &Read) -> Tip {
    let side = Side {
        branch: None,
        read: read.clone(),
    };
    side.tip().unwrap().clone()
}

/// A report in short: `one: two[a b+3] ?2`.
fn told(report: &[WorktreeConflicts]) -> Vec<String> {
    let name = |path: &str| path.rsplit('/').next().unwrap().to_owned();
    let with = |with: &ConflictWith| {
        let more = match with.more {
            0 => String::new(),
            more => format!("+{more}"),
        };
        format!(" {}[{}{more}]", with.name, with.files.join(" "))
    };
    (report.iter())
        .map(|w| {
            let others: String = w.with.iter().map(with).collect();
            let unchecked = match w.unchecked {
                0 => String::new(),
                n => format!(" ?{n}"),
            };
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
    // What git wrote is in Hive's store.
    assert!(
        w.kept(|kept| Store {
            dir: kept.store.clone().unwrap()
        }
        .size())
            > 0
    );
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
    assert_eq!(w.found(), ["repo: ?2", "one: ?2"]);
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
    // One that cannot be read is an error, not a whole history.
    let repo = Repo::of(&dir).unwrap();
    std::fs::create_dir(dir.join(".git/shallow")).unwrap();
    let store = Store {
        dir: w.kept(|kept| kept.store.clone().unwrap()),
    };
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
    }
    assert_eq!(w.found(), ["one: two[a]", "two: one[a]"]);
    assert!(!spy.exists(), "a program of the repository ran");
}

#[test]
fn a_run_reads_only_what_changed_and_merges_only_new_pairs() {
    let mut w = World::new(&["one", "two", "three"]);
    for name in ["one", "two", "three"] {
        w.write(name, "a", &edited(1, name));
    }
    assert_eq!(w.found().len(), 3);
    let known = |w: &World| w.kept(|kept| (kept.sides.clone(), kept.merges.clone()));
    let (sides, merges) = known(&w);
    assert_eq!(merges.len(), 3);
    // Nothing changed: no git at all.
    {
        let _git = fake::on("rev-parse", Act::Hang);
        assert_eq!(w.run(), []);
    }
    assert_eq!(known(&w), (sides.clone(), merges.clone()));
    // A file already changed is changed again, with no word of it: seen by its time.
    w.write("one", "a", &edited(1, "one again"));
    assert_eq!(w.run(), []);
    let (now, new) = known(&w);
    let top = w.top.clone();
    let path = |name: &str| top.join(name).display().to_string();
    assert_ne!(now[&path("one")], sides[&path("one")]);
    assert_eq!(now[&path("two")], sides[&path("two")]);
    // The pairs of one are new, the other's result is the one of before.
    assert_eq!(new.len(), 3);
    assert_eq!(new.keys().filter(|key| merges.contains_key(key)).count(), 1);
    // A new file, once its status tells.
    w.write("one", "c", "c");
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
        let _git = fake::on("write-tree", Act::Hang);
        assert_eq!(w.found(), ["two: three[a]", "three: two[a]"]);
    }
    // …unless an agent edited it meanwhile.
    w.write("one", "a", &edited(1, "one"));
    w.radar.touched(&path("one"));
    w.radar.noted(&path("one"), &status(1));
    w.radar.noted(&path("one"), &status(0));
    assert_eq!(w.found().len(), 3);
    // Another branch there, then a worktree removed.
    run(&w.at("one"), &["switch", "-q", "-c", "other"]);
    w.project.worktrees[1].branch = Some("other".into());
    assert_eq!(w.run(), []);
    assert_eq!(known(&w).0[&path("one")].branch.as_deref(), Some("other"));
    w.project.worktrees.remove(1);
    assert_eq!(w.found(), ["two: three[a]", "three: two[a]"]);
    assert_eq!(known(&w).1.len(), 1);
}

#[test]
fn a_file_written_while_it_is_read_is_read_again() {
    let w = World::new(&["one"]);
    w.write("one", "a", &edited(1, "one"));
    assert_eq!(w.run(), []);
    let path = w.at("one").display().to_string();
    let marked = |kept: &mut Kept| {
        let read = &mut kept.sides.get_mut(&path).unwrap().read;
        let tip = read_tip(read);
        let marks = tip.marks;
        *read = Read::Commit(Box::new(Tip { marks: None, ..tip }));
        marks
    };
    assert!(w.kept(marked).is_some());
    // As if it had been: the marks are none, whatever the files are.
    assert_eq!(w.run(), []);
    assert!(w.kept(marked).is_some());
    // One written as it is read: tried a few times, as a busy machine may take longer to start.
    let dir = w.kept(|kept| kept.store.clone().unwrap());
    let stopped = AtomicBool::new(false);
    let run = Run {
        store: &Store { dir },
        until: Instant::now() + BUDGET,
        stopped: &stopped,
    };
    let during = (0..20).any(|i| {
        std::fs::write(w.at("one").join("a"), format!("new {i}")).unwrap();
        let read = read(&run, &w.project.worktrees[1], true).unwrap();
        matches!(read, Read::Commit(tip) if tip.marks.is_none())
    });
    assert!(during);
    let since = |ago: u64| {
        let since = SystemTime::now() - Duration::from_secs(ago);
        marks(&w.at("one"), &BTreeSet::from([b"a".to_vec()]), Some(since))
    };
    assert_eq!(since(60), None);
    w.write("one", "a", "old");
    assert!(since(60).is_some());
    // The marks tell a size, a time and a file that is gone.
    let dir = w.at("one");
    let of = |files: &[&str]| {
        let files = files.iter().map(|f| f.as_bytes().to_vec()).collect();
        marks(&dir, &files, None)
    };
    let was = of(&["a"]);
    assert_eq!(of(&["a"]), was);
    w.write("one", "a", "x");
    assert_ne!(of(&["a"]), was);
    std::fs::remove_file(dir.join("a")).unwrap();
    assert_ne!(of(&["a"]), was);
    assert_ne!(of(&["a"]), of(&[]));
    // Of the first ones only.
    let many: BTreeSet<Vec<u8>> = (0..=LOOKED).map(|i| format!("{i:05}").into()).collect();
    let before = marks(&dir, &many, None);
    w.write("one", &format!("{LOOKED:05}"), "x");
    assert_eq!(marks(&dir, &many, None), before);
    w.write("one", "00000", "x");
    assert_ne!(marks(&dir, &many, None), before);
}

#[test]
fn what_a_bound_left_out_is_said_not_to_be_checked_and_goes_on_in_the_next_run() {
    let mut w = World::new(&["one", "two", "three"]);
    for name in ["one", "two", "three"] {
        w.write(name, "a", &edited(1, name));
    }
    w.radar.limits.pairs = 2;
    let first = ["one: two[a] three[a]", "two: one[a] ?1", "three: one[a] ?1"];
    assert_eq!(w.found(), first);
    // It asked for another run itself.
    let wakes = || {
        let woken = std::pin::pin!(w.radar.woken());
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        std::future::Future::poll(woken, &mut context).is_ready()
    };
    assert!(wakes());
    let all = [
        "one: two[a] three[a]",
        "two: one[a] three[a]",
        "three: one[a] two[a]",
    ];
    assert_eq!(w.found(), all);
    assert!(!wakes());
    assert_eq!(w.run(), []);
    // At most so many worktrees, the main one always, wherever it is listed.
    w.project.worktrees.rotate_left(1);
    w.radar.limits.sides = 3;
    let cut = ["one: two[a] ?1", "two: one[a] ?1", "three: ?3"];
    assert_eq!(w.found(), cut);
}

#[test]
fn a_report_lists_so_many_files_and_fits_in_a_message() {
    let mut w = World::new(&["one", "two", "three"]);
    for name in ["one", "two", "three"] {
        for file in ["a", "b", "c"] {
            w.write(name, file, &edited(1, name));
        }
    }
    w.radar.limits.files = 2;
    let found = w.found();
    assert_eq!(found[0], "one: two[a b+1] three[a b+1]");
    let entry = w.kept(|kept| serde_json::to_vec(&kept.report[0].with[0]).unwrap().len());
    // Room for one entry only: the others are not told, so not as clean.
    w.radar.limits.report = entry;
    w.changed("one");
    assert_eq!(w.found(), ["one: two[a b+1] ?1", "two: ?2", "three: ?2"]);
    w.radar.limits.report = entry - 1;
    w.changed("one");
    assert_eq!(w.found(), ["one: ?2", "two: ?2", "three: ?2"]);
}

#[test]
fn a_run_out_of_time_or_stopped_goes_on_later() {
    let mut w = World::new(&["one", "two"]);
    for name in ["one", "two"] {
        w.write(name, "a", &edited(1, name));
    }
    w.radar.limits.budget = Duration::ZERO;
    assert_eq!(w.found(), ["one: ?2", "two: ?2"]);
    assert!(w.kept(|kept| kept.unfinished && kept.sides.is_empty()));
    // A merge the run's end cut is tried again, one that takes too long by itself is not.
    w.radar.limits.budget = Duration::from_secs(4);
    {
        let _git = fake::on("merge-tree", Act::Hang);
        assert_eq!(w.found(), ["one: ?1", "two: ?1"]);
        assert!(w.kept(|kept| kept.unfinished && kept.merges.is_empty()));
    }
    w.radar.limits.budget = BUDGET;
    assert_eq!(w.found(), ["one: two[a]", "two: one[a]"]);
    // The forks too.
    w.write("one", "a", &edited(1, "one again"));
    w.radar.limits.budget = Duration::from_secs(4);
    {
        let _git = fake::on("merge-base", Act::Hang);
        assert_eq!(w.found(), ["one: ?2", "two: ?1"]);
        assert!(w.kept(|kept| kept.unfinished));
    }
    w.radar.limits.budget = BUDGET;
    assert_eq!(w.found(), ["one: two[a]", "two: one[a]"]);
    w.radar.stop();
    w.changed("one");
    assert_eq!(w.found(), ["one: ?2", "two: ?1"]);
}

#[test]
fn a_merge_git_fails_on_is_neither_clean_nor_tried_again() {
    let w = World::new(&["one", "two"]);
    for name in ["one", "two"] {
        w.write(name, "a", &edited(1, name));
    }
    assert_eq!(w.found().len(), 2);
    // An object git lost.
    w.kept(|kept| {
        let failed = kept.merges.values_mut().map(|merge| *merge = Merge::Failed);
        assert_eq!(failed.count(), 1);
        kept.unfinished = true;
    });
    assert_eq!(w.found(), ["one: ?1", "two: ?1"]);
    assert!(!w.kept(|kept| kept.unfinished));
}

#[test]
fn a_worktree_git_cannot_read_is_not_compared_and_the_others_are() {
    let mut w = World::new(&["one", "two"]);
    for name in ["one", "two"] {
        w.write(name, "a", &edited(1, name));
    }
    w.list("nowhere", Some("nowhere"));
    let found = ["one: two[a] ?1", "two: one[a] ?1", "nowhere: ?3"];
    assert_eq!(w.found(), found);
    // Not tried again until it changes.
    assert_eq!(w.run(), []);
    assert!(!w.kept(|kept| kept.unfinished));
    // The main one unread: nothing is compared.
    w.project.worktrees[0].path = w.at("nowhere2").display().to_string();
    assert_eq!(w.found(), ["one: ?3", "two: ?3", "nowhere: ?3"]);
}

#[test]
fn a_repository_or_a_git_it_cannot_work_with_says_nothing() {
    let mut w = World::new(&["one", "two"]);
    for name in ["one", "two"] {
        w.write(name, "a", &edited(1, name));
    }
    w.radar.limits.git = (99, 0);
    assert_eq!(w.run(), []);
    w.radar.limits.git = GIT;
    let nowhere = w.at("nowhere").display().to_string();
    let path = std::mem::replace(&mut w.project.path, nowhere);
    assert_eq!(w.run(), []);
    w.project.path = path;
    // Neither a group, nor a folder project, nor one with no worktree listed.
    for (group, folder) in [(true, false), (true, true), (false, true)] {
        (w.project.group, w.project.folder) = (group, folder);
        assert_eq!(w.run(), []);
    }
    (w.project.group, w.project.folder) = (false, false);
    let worktrees = std::mem::take(&mut w.project.worktrees);
    assert_eq!(w.run(), []);
    w.project.worktrees = worktrees;
    assert_eq!(w.found().len(), 2);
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
    // What the merges wrote is not kept: no object of a merged tree, only the snapshots'.
    assert!(dir.join("store.git/objects").is_dir());
    assert!(!dir.join("merged").exists());
    let objects = files(&dir.join("store.git/objects"));
    // Its alternates, then a blob, a tree and a commit for each of the two.
    assert_eq!(objects.len(), 1 + 2 * 3, "{:?}", objects.keys());
    // No index is left in it.
    let entries = std::fs::read_dir(&dir).unwrap().flatten();
    assert!(!{ entries }.any(|e| e.path().extension().is_some_and(|e| e == "index")));
    // Its project leaves the space: the apps are told, and it is all read again once back.
    assert_eq!(
        w.radar.run(&[], Instant::now()),
        [(w.project.id.clone(), vec![])]
    );
    assert!(!dir.exists());
    assert_eq!(w.radar.run(&[], Instant::now()), []);
    assert_eq!(w.found().len(), 2);
    // Past its size it goes, the report stays, and the repository rests.
    w.radar.limits.store = 1;
    w.changed("one");
    let start = Instant::now();
    let run = |w: &World, at| w.radar.run(std::slice::from_ref(&w.project), at);
    assert_eq!(told(&run(&w, start)[0].1), ["one: ?2", "two: ?1"]);
    assert!(!dir.exists());
    assert_eq!(store(&w), None);
    w.radar.limits.store = STORE_CAP;
    let almost = start + PAUSE - Duration::from_millis(1);
    assert_eq!(run(&w, almost), []);
    assert_eq!(told(&run(&w, start + PAUSE)[0].1).len(), 2);
    assert_eq!(w.report(), ["one: two[a]", "two: one[a]"]);
    // One that said nothing leaves without a word.
    run_away(&w);
}

/// A project with no conflict leaves the space.
fn run_away(w: &World) {
    run(&w.at("one"), &["checkout", "-q", "a"]);
    w.changed("one");
    assert_eq!(w.found(), [""; 0]);
    assert_eq!(w.radar.run(&[], Instant::now()), []);
}

#[test]
fn the_planner_pairs_sides_that_share_a_file_the_main_branch_first() {
    let set = |files: &[&str]| -> BTreeSet<Vec<u8>> {
        files.iter().map(|f| f.as_bytes().to_vec()).collect()
    };
    let none = set(&[]);
    let files = [
        &["a", "d/x"][..],
        &["b"],
        &["d", "b"],
        &["ab"],
        &["a"],
        &["a"],
    ]
    .map(set);
    let side = |commit, base, files| Candidate {
        commit,
        base,
        files,
    };
    let sides = [
        side("m", "m", &none),
        side("1", "m", &files[0]),
        side("2", "old", &files[1]),
        side("3", "m", &files[2]),
        side("4", "old", &files[3]),
        // Two worktrees on one commit.
        side("5", "m", &files[4]),
        side("5", "m", &files[5]),
        // Nothing changed since it left.
        side("old", "old", &none),
    ];
    let expected = [(0, 2), (0, 4), (1, 3), (1, 5), (1, 6), (2, 3)];
    assert_eq!(suspects(&sides), expected);
    assert_eq!(suspects(&[]), []);
    assert_eq!(plan(&expected, |pair| pair == (0, 2), 2), [(0, 4), (1, 3)]);
    assert_eq!(plan(&expected, |_| true, 9), []);
    // A file and a folder of that name, either way round; a name's start is not its folder.
    assert!(share(&set(&["d/e/f"]), &set(&["d"])) && share(&set(&["d/e"]), &set(&["d/e/f"])));
    assert!(!share(&set(&["de/f"]), &set(&["d", "e"])));
}

#[test]
fn a_merges_exit_and_output_are_read_as_git_documents_them() {
    let id = "0123456789012345678901234567890123456789";
    let out = |rest: &str| format!("{id}\0{rest}").into_bytes();
    let of = |code, rest| merged(code, &out(rest));
    assert_eq!(of(Some(0), ""), Merge::Clean);
    let files = vec![b"a\n".to_vec(), b"b c".to_vec()];
    assert_eq!(of(Some(1), "b c\0a\n\0"), Merge::Conflict(files));
    assert_eq!(of(Some(1), ""), Merge::Conflict(Vec::new()));
    for failed in [
        of(Some(128), "a\0"),
        of(None, ""),
        merged(Some(1), b""),
        merged(Some(0), b""),
        merged(Some(1), b"a\0b\0"),
    ] {
        assert_eq!(failed, Merge::Failed);
    }
}

#[test]
fn a_conflict_that_names_no_file_is_told() {
    let w = World::new(&["one", "two"]);
    for name in ["one", "two"] {
        w.write(name, "a", &edited(1, name));
    }
    assert_eq!(w.found().len(), 2);
    w.kept(|kept| {
        let mut merges = kept.merges.values_mut();
        *merges.next().unwrap() = Merge::Conflict(Vec::new());
        drop(merges);
        kept.unfinished = true;
    });
    assert_eq!(w.found(), ["one: two[]", "two: one[]"]);
}

#[test]
fn versions_of_git_and_the_rest_after_a_run() {
    assert_eq!(version(b"git version 2.39.5 (Apple Git-154)\n"), (2, 39));
    assert_eq!(version(b"git version 2.38.0.windows.1\n"), (2, 38));
    assert_eq!(version(b"git version 3.0"), (3, 0));
    for odd in [&b""[..], b"git", b"git version x.y"] {
        assert_eq!(version(odd), (0, 0));
    }
    let secs = Duration::from_secs;
    assert_eq!(rest(Duration::ZERO), secs(5));
    assert_eq!(rest(secs(2)), secs(18));
}

#[test]
fn a_run_that_is_over_starts_no_git_and_a_lost_commit_is_not_compared() {
    let w = World::new(&["one", "two"]);
    for name in ["one", "two"] {
        w.write(name, "a", &edited(1, name));
    }
    assert_eq!(w.found().len(), 2);
    let dir = w.kept(|kept| kept.store.clone().unwrap());
    let ended = |until: Instant, stopped: bool| {
        let stopped = AtomicBool::new(stopped);
        let store = &Store { dir: dir.clone() };
        let run = Run {
            store,
            until,
            stopped: &stopped,
        };
        let version = run.git(&["version"], &[]);
        version.err().map(|err| err.kind())
    };
    let later = Instant::now() + BUDGET;
    assert_eq!(ended(later, false), None);
    assert_eq!(ended(later, true), Some(io::ErrorKind::TimedOut));
    let now = Instant::now();
    assert_eq!(ended(now, false), Some(io::ErrorKind::TimedOut));
    // Where a commit git no longer has left the main branch cannot be told.
    let path = w.at("one").display().to_string();
    w.kept(|kept| {
        let read = &mut kept.sides.get_mut(&path).unwrap().read;
        *read = Read::Commit(Box::new(Tip {
            commit: "0".repeat(40),
            fork: None,
            ..read_tip(read)
        }));
        kept.unfinished = true;
    });
    assert_eq!(w.found(), ["one: ?2", "two: ?1"]);
    assert_eq!(w.kept(|kept| kept.sides[&path].read.clone()), Read::Failed);
    assert!(!w.kept(|kept| kept.unfinished));
}

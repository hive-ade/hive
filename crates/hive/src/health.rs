//! Worktree health for the sidebar: files and lines changed, commits ahead of and behind the branch of
//! the main worktree, whether its own commits are all merged there, and when the last commit was made.
//! It only reads: Hive never merges anything (#12).

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use hive_protocol::{Project, Worktree, WorktreeStatus};

use crate::changes::{self, Totals};
use crate::git;

/// How often every followed worktree is checked again.
pub const INTERVAL: Duration = Duration::from_secs(30);

/// Set in a service's environment to a number of milliseconds, the interval instead of
/// [`INTERVAL`]: the tests' services, which cannot wait 30 s for a tick.
pub const INTERVAL_MS: &str = "HIVE_HEALTH_INTERVAL_MS";

/// The interval [`INTERVAL_MS`]'s value `ms` sets: [`INTERVAL`] unless a whole number above 0.
pub fn interval(ms: Option<&std::ffi::OsStr>) -> Duration {
    let ms = ms.and_then(|ms| ms.to_str()?.parse().ok());
    ms.filter(|&ms| ms > 0)
        .map_or(INTERVAL, Duration::from_millis)
}

/// The status of `project`'s worktree `w`, `None` when git fails. The main worktree is
/// counted against nothing; the others against its branch, when it has one. `totals`: its
/// changes against `HEAD` when already counted (`changes::answer`), so git is not run again.
pub fn of(project: &Project, w: &Worktree, totals: Option<Totals>) -> Option<WorktreeStatus> {
    // A group's folder is no repository (14.1): git is not even asked.
    if project.group {
        return None;
    }
    let own = w.branch.as_deref();
    read(Path::new(&w.path), own, branch(project, w), totals).ok()
}

/// The branch `project`'s worktree `w` is counted against: the main worktree's, for any other
/// worktree, when it has one; in a jj repository, whose main worktree is detached, its trunk
/// (28.26). The Changes panel's `branch` base (9.11) compares with it too.
pub fn branch<'a>(project: &'a Project, w: &Worktree) -> Option<&'a str> {
    base(project).filter(|_| !w.main)
}

/// The branch `project`'s linked worktrees are counted against ([`branch`]).
fn base(project: &Project) -> Option<&str> {
    let main = project.worktrees.iter().find(|w| w.main);
    let main = main.and_then(|m| m.branch.as_deref());
    main.or(project.trunk.as_deref())
}

/// Gives every worktree of `projects` its status ([`statuses`]).
pub fn fill(mut projects: Vec<&mut Project>) {
    let shared: Vec<&Project> = projects.iter().map(|p| &**p).collect();
    // One status per worktree, in the projects' and their worktrees' order.
    let found: Vec<_> = (statuses(&shared, None).into_iter())
        .map(|(_, _, _, status)| status)
        .collect();
    let worktrees = projects.iter_mut().flat_map(|p| p.worktrees.iter_mut());
    for (w, status) in worktrees.zip(found) {
        w.status = status;
    }
}

/// The status of every worktree of `projects`, or only of the one at `only` (with its changes
/// against `HEAD` when already counted), in order: the project's and the worktree's indexes,
/// the worktree, its status. One `git for-each-ref` per project gives every branch's last
/// commit and counts (R32.2.1); then the worktrees' changes are counted side by side, on at
/// most one thread per core.
pub fn statuses<'a>(
    projects: &[&'a Project],
    only: Option<(&str, Option<Totals>)>,
) -> Vec<(usize, usize, &'a Worktree, Option<WorktreeStatus>)> {
    let totals = only.and_then(|(_, totals)| totals);
    let mut jobs = Vec::new();
    for (p, &project) in projects.iter().enumerate() {
        let chosen: Vec<_> = (project.worktrees.iter().enumerate())
            .filter(|(_, w)| only.is_none_or(|(path, _)| path == w.path))
            .collect();
        let branches: Vec<&str> = (chosen.iter())
            .filter_map(|(_, w)| w.branch.as_deref())
            .collect();
        let tips = tips(project, &branches);
        for (i, w) in chosen {
            let tip = w.branch.as_ref().and_then(|b| tips.get(b)).copied();
            jobs.push((p, i, project, w, tip));
        }
    }
    parallel(&jobs, workers(jobs.len()), |&(p, i, project, w, tip)| {
        (p, i, w, status(project, w, tip, totals))
    })
}

/// The status of `project`'s worktree `w` ([`of`]), from its branch's `tip` when read.
fn status(
    project: &Project,
    w: &Worktree,
    tip: Option<Tip>,
    totals: Option<Totals>,
) -> Option<WorktreeStatus> {
    let Some(tip) = tip else {
        return of(project, w, totals);
    };
    let dir = Path::new(&w.path);
    let totals = counted(dir, totals).ok()?;
    // The main worktree is counted against nothing.
    let counts = tip.counts.filter(|_| !w.main);
    let merged = merged(dir, w.branch.as_deref(), counts);
    Some(built(tip.seconds, totals, counts, merged))
}

/// What `git for-each-ref` says of a branch: its last commit's time, and its commits ahead of
/// and behind the project's base branch when there is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Tip {
    seconds: u64,
    counts: Option<(u64, u64)>,
}

/// Most branches one `git for-each-ref` names: a command line well within Windows' 32 767
/// characters, whatever the names (a ref name is at most 255 bytes here).
const PATTERNS: usize = 100;

/// The tips of `project`'s `branches` (its worktrees'), by branch name, from one
/// `git for-each-ref` in its main worktree (one per [`PATTERNS`] branches), counted against its
/// [`base`]: only those branches, so git counts no other. None for a group, with no branch, or
/// when git cannot tell (`%(ahead-behind)` needs git 2.41, a remote's may be older; the base
/// branch gone; the time limit): a branch missing here is read in its own worktree ([`of`]).
fn tips(project: &Project, branches: &[&str]) -> HashMap<String, Tip> {
    let branches: Vec<String> = (branches.iter())
        .map(|b| format!("refs/heads/{b}"))
        .collect();
    let base = base(project);
    // A name that would end the atom, or start another, is left to each worktree.
    let fits = base.is_none_or(|base| !base.contains([')', '%']));
    if project.group || !fits {
        return HashMap::new();
    }
    let mut format = String::from("--format=%(refname) %(committerdate:unix)");
    if let Some(base) = base {
        format.push_str(&format!(" %(ahead-behind:refs/heads/{base})"));
    }
    let mut tips = HashMap::new();
    for chunk in branches.chunks(PATTERNS) {
        let args: Vec<&str> = ["for-each-ref", format.as_str()]
            .into_iter()
            .chain(chunk.iter().map(String::as_str))
            .collect();
        let out = git(Path::new(&project.path), &args).unwrap_or_default();
        tips.extend(parse_tips(&out, base.is_some()));
    }
    tips
}

/// [`tips`]' lines: a branch's full ref and its time, and when `counted` its commits ahead and
/// behind. A line that is not that is left out.
fn parse_tips(out: &[u8], counted: bool) -> HashMap<String, Tip> {
    let text = String::from_utf8_lossy(out);
    let tip = |line: &str| {
        let (name, numbers) = line.split_once(' ')?;
        let name = name.strip_prefix("refs/heads/")?;
        let numbers: Vec<u64> = (numbers.split(' ').map(str::parse))
            .collect::<Result<_, _>>()
            .ok()?;
        let counts = match (numbers.as_slice(), counted) {
            ([_], false) => None,
            ([_, ahead, behind], true) => Some((*ahead, *behind)),
            _ => return None,
        };
        let seconds = *numbers.first()?;
        Some((name.to_owned(), Tip { seconds, counts }))
    };
    text.lines().filter_map(tip).collect()
}

/// How many threads count `jobs` worktrees' changes: one per core, and no more than the jobs.
fn workers(jobs: usize) -> usize {
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    cores.min(jobs)
}

/// Starts `job` on a thread of `scope`: whether the system gave one.
type Start<'a> = dyn for<'scope, 'env> Fn(
        &'scope std::thread::Scope<'scope, 'env>,
        Box<dyn FnOnce() + Send + 'scope>,
    ) -> bool
    + Sync
    + 'a;

/// [`Start`] as the system gives threads: a refusal is no panic (one would end the service,
/// and every terminal with it).
fn start<'scope>(
    scope: &'scope std::thread::Scope<'scope, '_>,
    job: Box<dyn FnOnce() + Send + 'scope>,
) -> bool {
    std::thread::Builder::new().spawn_scoped(scope, job).is_ok()
}

/// `work` done on every item of `items` by `workers` threads at once ([`share`]), the answers
/// in the items' order. (No branch of its own: every copy of it is run whole.)
fn parallel<T: Sync, R: Send>(
    items: &[T],
    workers: usize,
    work: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let (tx, rx) = std::sync::mpsc::channel();
    let each = |i: usize| {
        // The receiver outlives every thread.
        let _ = items.get(i).map(|item| tx.send((i, work(item))));
    };
    share(items.len(), workers, &start, &each);
    drop(tx);
    let mut done: Vec<(usize, R)> = rx.into_iter().collect();
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, r)| r).collect()
}

/// `each` of `0..count`, once each, on `workers` threads started by `start`: each takes the
/// next index no other took; those started do all the work, and with none the calling thread
/// does.
fn share(count: usize, workers: usize, start: &Start<'_>, each: &(dyn Fn(usize) + Sync)) {
    let next = AtomicUsize::new(0);
    let drain = || {
        // Bounded by the count: each turn takes one.
        for _ in 0..count {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= count {
                break;
            }
            each(i);
        }
    };
    std::thread::scope(|scope| {
        let drain = &drain;
        let started = (0..workers)
            .filter(|_| start(scope, Box::new(drain)))
            .count();
        if started == 0 {
            drain();
        }
    });
}

/// The status of the worktree at `dir`, on the branch `own` (detached: none), against `base`.
fn read(
    dir: &Path,
    own: Option<&str>,
    base: Option<&str>,
    totals: Option<Totals>,
) -> io::Result<WorktreeStatus> {
    let [seconds] = numbers(&git(dir, &["log", "-1", "--format=%ct", "HEAD", "--"])?)?;
    let totals = counted(dir, totals)?;
    let counts = match base {
        Some(base) => {
            // A full ref name: a branch can never be read as an option.
            let range = format!("HEAD...refs/heads/{base}");
            let args = ["rev-list", "--left-right", "--count", &range, "--"];
            let [ahead, behind] = numbers(&git(dir, &args)?)?;
            Some((ahead, behind))
        }
        None => None,
    };
    let merged = merged(dir, own, counts);
    Ok(built(seconds, totals, counts, merged))
}

/// The reflog entries [`merged`] looks for: a commit made (git's own words for each command that
/// makes one), or where what came before is another branch's.
const MADE: &str = "^(commit|cherry-pick|revert|am)[ :]";
const STARTED: &str = "^(branch: (Created|Reset)|checkout:)";

/// Whether the work of the worktree at `dir`, on the branch `own` (detached: none), is all on the
/// base branch: nothing is ahead of it, and a commit was made on it since it was created. A new
/// worktree has nothing ahead either, and is not merged. A branch merged by fast-forward is at a
/// commit of the base as a new one is, so only its reflog tells them apart (git is asked for it
/// only then). With no such entry (a reflog off or expired, a branch whose commits all came from
/// a remote) or a git that fails, it is not merged: "merged" is what chooses a worktree for
/// removal, so it is never a guess.
fn merged(dir: &Path, own: Option<&str>, counts: Option<(u64, u64)>) -> bool {
    if counts.is_none_or(|(ahead, _)| ahead > 0) {
        return false;
    }
    // A full ref name: a branch can never be read as an option.
    let log = own.map_or("HEAD".to_owned(), |own| format!("refs/heads/{own}"));
    let (made, started) = (
        format!("--grep-reflog={MADE}"),
        format!("--grep-reflog={STARTED}"),
    );
    let newest = [
        "log",
        "-g",
        "-1",
        "--no-show-signature",
        "--extended-regexp",
        &made,
        &started,
        "--format=%gs",
        &log,
        "--",
    ];
    let found = git(dir, &newest).unwrap_or_default();
    !found.is_empty() && !found.starts_with(b"branch:") && !found.starts_with(b"checkout:")
}

/// `totals` when already counted, else the worktree's changes ([`count`]).
fn counted(dir: &Path, totals: Option<Totals>) -> io::Result<Totals> {
    match totals {
        Some(totals) => Ok(totals),
        None => count(dir),
    }
}

/// A status from its parts; `counts` are the commits ahead of and behind the base branch.
fn built(seconds: u64, totals: Totals, counts: Option<(u64, u64)>, merged: bool) -> WorktreeStatus {
    let (ahead, behind) = (counts.map(|c| c.0), counts.map(|c| c.1));
    WorktreeStatus {
        changes: totals.files,
        added: totals.added,
        removed: totals.removed,
        ahead,
        behind,
        merged,
        last_commit_ms: seconds.saturating_mul(1000),
    }
}

/// The worktree's changes against `HEAD`, as `changes::list` totals them, read with the
/// repository's filter drivers off (R32.5.8: a read Hive makes on its own). A `git diff` that
/// fails or times out leaves the files counted, with no lines: it never hides the status.
fn count(dir: &Path) -> io::Result<Totals> {
    let off = git::FiltersOff::of(dir)?;
    let read = |args: &[&str]| git::output_off(dir, &off, args, &[0]);
    let entries = changes::parse_status(&read(&changes::STATUS)?);
    // A clean worktree has no lines to count: `git diff` is not run (19.5).
    if entries.is_empty() {
        return Ok(Totals::default());
    }
    let Ok(numstat) = read(&changes::numstat("HEAD")) else {
        return Ok(Totals {
            files: entries.len() as u64,
            ..Totals::default()
        });
    };
    Ok(changes::totals(
        dir,
        &entries,
        &changes::parse_numstat(&numstat),
    ))
}

/// Exactly `N` numbers separated by white space.
fn numbers<const N: usize>(out: &[u8]) -> io::Result<[u64; N]> {
    let text = String::from_utf8_lossy(out);
    let bad = || io::Error::other(format!("unexpected git output: {:?}", text.trim()));
    let parsed: Vec<u64> = text
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()
        .map_err(|_| bad())?;
    parsed.try_into().map_err(|_| bad())
}

/// `git <args>` in `dir`, a read Hive makes on its own ([`git::background`]: nothing fetched).
fn git(dir: &Path, args: &[&str]) -> io::Result<Vec<u8>> {
    git::output_off(dir, &git::FiltersOff::NONE, args, &[0])
}

/// The last status sent to the app, by worktree path, so only changes are sent again.
#[derive(Debug, Default)]
pub struct Sent(HashMap<String, Option<WorktreeStatus>>);

impl Sent {
    /// Remembers `status` as sent for `path`; true when it is not the one sent last.
    pub fn changed(&mut self, path: &str, status: &Option<WorktreeStatus>) -> bool {
        self.0.insert(path.to_owned(), status.clone()).as_ref() != Some(status)
    }

    /// The status last sent for `path`; `None` when none was.
    pub fn get(&self, path: &str) -> Option<Option<WorktreeStatus>> {
        self.0.get(path).cloned()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;

    pub(crate) fn run(dir: &Path, args: &[&str]) {
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_COMMITTER_DATE", "1700000000 +0000")
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }

    pub(crate) fn commit(dir: &Path, name: &str) {
        std::fs::write(dir.join(name), name).unwrap();
        run(dir, &["add", name]);
        run(dir, &["commit", "-q", "-m", name]);
    }

    /// Gives the repository at `dir` (with a commit) a filter driver `name` on every file, whose
    /// `clean` and `smudge` each add `name` as a line to `spy`; commits `f` and `.gitattributes` through
    /// it, then changes `f` keeping its size, so only its content, read through the filter,
    /// tells. `spy` is then removed: it exists again only once the filter ran again.
    pub(crate) fn spied(dir: &Path, name: &str, spy: &Path) {
        let filter = format!("echo {name} >> '{}'; cat", spy.display());
        run(dir, &["config", &format!("filter.{name}.clean"), &filter]);
        run(dir, &["config", &format!("filter.{name}.smudge"), &filter]);
        std::fs::write(dir.join(".gitattributes"), format!("* filter={name}\n")).unwrap();
        run(dir, &["add", ".gitattributes"]);
        commit(dir, "f");
        assert!(spy.exists(), "the filter of {name} never ran");
        std::fs::remove_file(spy).unwrap();
        std::fs::write(dir.join("f"), "g").unwrap();
    }

    /// A partial clone (`--filter=blob:none`) at `<top>/clone` of a repository at `<top>/src`
    /// whose `a` it never fetched, changed in its worktree; its `remote.origin.uploadpack` adds a
    /// line to `<top>/fetched` before it serves a fetch. The clone and that file.
    pub(crate) fn partial(top: &Path) -> (PathBuf, PathBuf) {
        let (src, clone, fetched) = (top.join("src"), top.join("clone"), top.join("fetched"));
        std::fs::create_dir(&src).unwrap();
        run(&src, &["init", "-q", "-b", "main"]);
        commit(&src, "a");
        run(&src, &["config", "uploadpack.allowFilter", "true"]);
        let url = format!("file://{}", src.display());
        let clone_args = ["clone", "-q", "--filter=blob:none", "--no-checkout"];
        run(top, &[&clone_args[..], &[&url, "clone"]].concat());
        // Its index from `HEAD`'s tree: no blob is read.
        run(&clone, &["reset", "-q"]);
        let spy = format!("echo ran >> '{}'; git-upload-pack", fetched.display());
        run(&clone, &["config", "remote.origin.uploadpack", &spy]);
        std::fs::write(clone.join("a"), "changed\n").unwrap();
        (clone, fetched)
    }

    pub(crate) fn worktree(path: &Path, branch: Option<&str>, main: bool) -> Worktree {
        let path = path.display().to_string();
        Worktree {
            id: path.clone(),
            name: String::new(),
            path,
            branch: branch.map(Into::into),
            main,
            claude: false,
            status: None,
            review_of: None,
        }
    }

    /// A status not merged.
    fn status(totals: (u64, u64, u64), counts: Option<(u64, u64)>) -> Option<WorktreeStatus> {
        let (changes, added, removed) = totals;
        Some(WorktreeStatus {
            changes,
            added,
            removed,
            ahead: counts.map(|c| c.0),
            behind: counts.map(|c| c.1),
            merged: false,
            last_commit_ms: 1_700_000_000_000,
        })
    }

    #[test]
    fn the_interval_is_30_s_unless_the_tests_set_milliseconds() {
        let ms = |ms: &str| interval(Some(std::ffi::OsStr::new(ms)));
        assert_eq!(interval(None), INTERVAL);
        assert_eq!(ms("250"), Duration::from_millis(250));
        for bad in ["0", "-1", "x", ""] {
            assert_eq!(ms(bad), INTERVAL, "{bad}");
        }
    }

    #[test]
    fn worktrees_are_counted_against_the_main_branch() {
        let tmp = tempfile::tempdir().unwrap();
        let root: PathBuf = crate::paths::canonical(tmp.path()).unwrap().join("r");
        std::fs::create_dir(&root).unwrap();
        run(&root, &["init", "-q", "-b", "main"]);
        commit(&root, "a");
        let wt = |name: &str| root.join(".claude/worktrees").join(name);
        for name in ["ahead", "merged", "detached"] {
            let path = wt(name).display().to_string();
            run(&root, &["worktree", "add", "-q", "-b", name, &path]);
        }
        run(&wt("detached"), &["switch", "-q", "--detach"]);
        commit(&wt("ahead"), "b");
        commit(&wt("ahead"), "c");
        commit(&root, "d");
        std::fs::write(wt("merged").join("new"), "").unwrap();
        std::fs::write(wt("merged").join("a"), "changed").unwrap();

        let mut project = Project {
            id: String::new(),
            name: String::new(),
            path: root.display().to_string(),
            worktrees: vec![
                worktree(&root, Some("main"), true),
                worktree(&wt("ahead"), Some("ahead"), false),
                worktree(&wt("merged"), Some("merged"), false),
                worktree(&wt("detached"), None, false),
                worktree(&wt("gone"), Some("gone"), false),
            ],
            error: None,
            group: false,
            folder: false,
            parent: None,
            jj: false,
            trunk: None,
        };
        let expected = [
            // The linked worktrees inside it are untracked folders, as `changes` lists them.
            status((3, 0, 0), None),
            status((0, 0, 0), Some((2, 1))),
            // An empty new file, and "a" changed on its one line.
            status((2, 1, 1), Some((0, 1))),
            status((0, 0, 0), Some((0, 1))),
            None,
        ];
        fill(vec![&mut project]);
        let got: Vec<_> = project.worktrees.iter().map(|w| w.status.clone()).collect();
        assert_eq!(got, expected);
        // Each worktree read on its own (R32.2.1's fallback) says the same.
        let alone: Vec<_> = (project.worktrees.iter())
            .map(|w| of(&project, w, None))
            .collect();
        assert_eq!(alone, expected);

        // With the main worktree detached there is nothing to count against; with no main
        // worktree listed, neither.
        run(&root, &["switch", "-q", "--detach"]);
        project.worktrees[0].branch = None;
        assert_eq!(
            of(&project, &project.worktrees[1], None),
            status((0, 0, 0), None)
        );
        // In a jj repository (28.26) the others count against its trunk; the main one, still
        // against nothing; the main worktree's own branch would come first.
        project.trunk = Some("main".into());
        assert_eq!(
            of(&project, &project.worktrees[1], None),
            status((0, 0, 0), Some((2, 1)))
        );
        assert_eq!(branch(&project, &project.worktrees[0]), None);
        project.worktrees[0].branch = Some("merged".into());
        assert_eq!(branch(&project, &project.worktrees[1]), Some("merged"));
        (project.trunk, project.worktrees[0].branch) = (None, None);
        // Changes already counted are not counted again.
        let counted = Totals {
            files: 9,
            added: 8,
            removed: 7,
        };
        assert_eq!(
            of(&project, &project.worktrees[1], Some(counted)),
            status((9, 8, 7), None)
        );
        project.worktrees.remove(0);
        assert_eq!(
            of(&project, &project.worktrees[0], None),
            status((0, 0, 0), None)
        );
        // A group's folder (14.1) has none, even in a repository.
        project.group = true;
        assert_eq!(of(&project, &project.worktrees[0], None), None);
        // A base branch that no longer exists is an error.
        let err = read(&wt("ahead"), Some("ahead"), Some("missing"), None)
            .unwrap_err()
            .to_string();
        assert!(err.starts_with("git rev-list"), "{err}");
    }

    #[test]
    fn a_worktree_is_merged_once_commits_made_on_it_are_on_the_base_and_never_when_new() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, mut project) = branched(tmp.path());
        let even = PathBuf::from(&project.worktrees[2].path);
        // What the tips and a worktree read alone both say.
        let merged = |project: &Project, i: usize| {
            let w = &project.worktrees[i];
            let alone = of(project, w, None).unwrap();
            let found = statuses(&[project], Some((&w.path, None))).remove(0).3;
            assert_eq!(found, Some(alone.clone()));
            alone.merged
        };
        // New, then only brought up to date: no commit of its own.
        assert!(!merged(&project, 2), "a new worktree");
        // Its own commit, not on the base, then there by fast-forward, then with more on it.
        commit(&even, "own");
        assert!(!merged(&project, 2), "ahead");
        run(&root, &["merge", "-q", "--ff-only", "even"]);
        assert!(merged(&project, 2), "fast-forward");
        commit(&root, "later");
        assert!(merged(&project, 2), "behind");
        // By a merge commit.
        assert!(!merged(&project, 1), "ahead by two");
        run(&root, &["merge", "-q", "--no-edit", "ahead"]);
        assert!(merged(&project, 1), "a merge commit");
        // Rebased first: its commits are others, and its own.
        commit(&even, "rebased");
        run(&even, &["rebase", "-q", "main"]);
        run(&root, &["merge", "-q", "--ff-only", "even"]);
        assert!(merged(&project, 2), "rebased");
        // Two commits to bring over, on a branch of their own.
        run(&even, &["switch", "-q", "-c", "side"]);
        commit(&even, "x");
        commit(&even, "y");
        let patch = root.with_file_name("patch").display().to_string();
        run(
            &even,
            &["format-patch", "-q", "-1", &format!("--output={patch}")],
        );
        run(&even, &["switch", "-q", "even"]);
        // Each other way git makes a commit; started again from the base first, the branch is a
        // new one, whatever it was before.
        let steps: [&[&str]; 3] = [
            &["revert", "--no-edit", "HEAD"],
            &["cherry-pick", "side~1"],
            &["am", "-q", &patch],
        ];
        for step in steps {
            commit(&root, step[0]);
            run(&even, &["switch", "-q", "-C", "even", "main"]);
            assert!(!merged(&project, 2), "started again before {step:?}");
            run(&even, step);
            assert!(!merged(&project, 2), "ahead by {step:?}");
            run(&root, &["merge", "-q", "--ff-only", "even"]);
            assert!(merged(&project, 2), "{step:?}");
        }
        // Detached, its own log tells: what it was on before says nothing of it.
        run(&even, &["switch", "-q", "--detach"]);
        project.worktrees[2].branch = None;
        assert!(!merged(&project, 2), "detached");
        commit(&even, "detached");
        run(&root, &["merge", "-q", "--ff-only", &head(&even)]);
        assert!(merged(&project, 2), "a detached one's commit");
        // Nothing says so without its log.
        std::fs::remove_file(root.join(".git/logs/refs/heads/ahead")).unwrap();
        assert!(!merged(&project, 1), "no reflog");
    }

    /// The commit checked out at `dir`.
    fn head(dir: &Path) -> String {
        let id = git::output(dir, &["rev-parse", "HEAD"], &[0]).unwrap();
        String::from_utf8(id).unwrap().trim().to_owned()
    }

    /// A health tick runs no filter driver of the repository, nor of a repository nested in it
    /// (R32.5.8), and still counts what changed; git run as before runs them.
    #[test]
    fn a_health_tick_runs_no_filter_of_the_repository() {
        let tmp = tempfile::tempdir().unwrap();
        let top = crate::paths::canonical(tmp.path()).unwrap();
        let (root, spy) = (top.join("r"), top.join("spy"));
        let inner = root.join("inner");
        std::fs::create_dir_all(&inner).unwrap();
        for dir in [&inner, &root] {
            run(dir, &["init", "-q", "-b", "main"]);
            commit(dir, "a");
        }
        // An embedded repository, with a filter of its own: `git status` looks into it.
        run(
            &root,
            &["-c", "advice.addEmbeddedRepo=false", "add", "inner"],
        );
        run(&root, &["commit", "-q", "-m", "inner"]);
        spied(&inner, "inner", &spy);
        spied(&root, "x", &spy);
        let mut project = Project {
            id: String::new(),
            name: String::new(),
            path: root.display().to_string(),
            worktrees: vec![worktree(&root, Some("main"), true)],
            error: None,
            group: false,
            folder: false,
            parent: None,
            jj: false,
            trunk: None,
        };
        fill(vec![&mut project]);
        assert!(!spy.exists(), "a filter ran on the health tick");
        // `f`, read as it is (a line for a line), and the embedded repository, on a new commit
        // and changed inside.
        let found = project.worktrees[0].status.clone();
        assert_eq!(
            found.as_ref().map(|s| (s.changes, s.added, s.removed)),
            Some((2, 2, 2))
        );
        assert_eq!(of(&project, &project.worktrees[0], None), found);
        assert!(!spy.exists(), "a filter ran on a worktree read alone");
        // Git run as Hive ran it before reads `f` through both filters.
        git::output(&root, &changes::STATUS, &[0]).unwrap();
        let ran = std::fs::read_to_string(&spy).unwrap();
        let mut ran: Vec<&str> = ran.lines().collect();
        ran.sort_unstable();
        ran.dedup();
        assert_eq!(ran, ["inner", "x"]);
    }

    /// A health tick in a partial clone fetches nothing (R32.5.8): the repository's
    /// `uploadpack` never runs; the file is counted, its lines unknown (0). Git run for the
    /// user fetches the blob.
    #[test]
    fn a_health_tick_fetches_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let top = crate::paths::canonical(tmp.path()).unwrap();
        let (clone, fetched) = partial(&top);
        let mut project = Project {
            id: String::new(),
            name: String::new(),
            path: clone.display().to_string(),
            worktrees: vec![worktree(&clone, Some("main"), true)],
            error: None,
            group: false,
            folder: false,
            parent: None,
            jj: false,
            trunk: None,
        };
        fill(vec![&mut project]);
        assert!(!fetched.exists(), "a health tick fetched");
        let status = project.worktrees[0].status.as_ref().unwrap();
        assert_eq!((status.changes, status.added, status.removed), (1, 0, 0));
        git::output(&clone, &changes::numstat("HEAD"), &[0]).unwrap();
        assert!(fetched.exists(), "the blob was there already");
    }

    /// When `ahead`'s last commit was made ([`branched`]); the others', 1 700 000 000.
    const LATER: u64 = 1_700_000_500;

    /// [`status`] of `ahead`'s worktree ([`branched`]), its last commit at [`LATER`].
    fn later(counts: Option<(u64, u64)>) -> Option<WorktreeStatus> {
        let status = status((0, 0, 0), counts);
        status.map(|s| WorktreeStatus {
            last_commit_ms: LATER * 1000,
            ..s
        })
    }

    /// A repository at `<tmp>/r` on `main` (two commits), with linked worktrees beside it on
    /// `ahead` (two commits more, one behind, the last at [`LATER`]) and `even`, and its
    /// project; its root.
    fn branched(tmp: &Path) -> (PathBuf, Project) {
        let root: PathBuf = crate::paths::canonical(tmp).unwrap().join("r");
        std::fs::create_dir(&root).unwrap();
        run(&root, &["init", "-q", "-b", "main"]);
        commit(&root, "a");
        // Beside it, so the main worktree has no untracked folders.
        let wt = |name: &str| root.with_file_name(format!("r-{name}"));
        for name in ["ahead", "even"] {
            let path = wt(name).display().to_string();
            run(&root, &["worktree", "add", "-q", "-b", name, &path]);
        }
        commit(&wt("ahead"), "b");
        std::fs::write(wt("ahead").join("c"), "c").unwrap();
        run(&wt("ahead"), &["add", "c"]);
        let committed = std::process::Command::new("git")
            .arg("-C")
            .arg(wt("ahead"))
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(["commit", "-q", "-m", "c"])
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_COMMITTER_DATE", format!("{LATER} +0000"))
            .status()
            .unwrap();
        assert!(committed.success());
        commit(&root, "d");
        run(&wt("even"), &["merge", "-q", "--ff-only", "main"]);
        let project = Project {
            id: root.display().to_string(),
            name: String::new(),
            path: root.display().to_string(),
            worktrees: vec![
                worktree(&root, Some("main"), true),
                worktree(&wt("ahead"), Some("ahead"), false),
                worktree(&wt("even"), Some("even"), false),
            ],
            error: None,
            group: false,
            folder: false,
            parent: None,
            jj: false,
            trunk: None,
        };
        (root, project)
    }

    /// Every worktree's status as `statuses` gives it, with its indexes.
    fn all(projects: &[&Project]) -> Vec<(usize, usize, Option<WorktreeStatus>)> {
        (statuses(projects, None).into_iter())
            .map(|(p, w, _, status)| (p, w, status))
            .collect()
    }

    #[test]
    fn one_for_each_ref_reads_every_branch_as_each_worktree_would() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, mut project) = branched(tmp.path());
        let tip = |seconds, counts| Tip { seconds, counts };
        let ws = ["main", "ahead", "even"];
        // Each branch its own time and counts.
        let ahead = ("ahead".to_owned(), tip(LATER, Some((2, 1))));
        let even = ("even".to_owned(), tip(1_700_000_000, Some((0, 0))));
        assert_eq!(
            tips(&project, &ws),
            HashMap::from([
                ("main".to_owned(), tip(1_700_000_000, Some((0, 0)))),
                ahead.clone(),
                even.clone(),
            ])
        );
        // Only the branches asked are read.
        assert_eq!(tips(&project, &ws[1..2]), HashMap::from([ahead.clone()]));
        assert_eq!(tips(&project, &ws[1..]), HashMap::from([ahead, even]));
        assert_eq!(
            all(&[&project]),
            [
                (0, 0, status((0, 0, 0), None)),
                (0, 1, later(Some((2, 1)))),
                (0, 2, status((0, 0, 0), Some((0, 0)))),
            ]
        );
        // None for no branch, for a group's folder, or a base git cannot be told of in the
        // format (`)` ends the atom, `%` starts another): those read each worktree.
        assert_eq!(tips(&project, &ws[..0]), HashMap::new());
        let mut group = project.clone();
        group.group = true;
        assert_eq!(tips(&group, &ws), HashMap::new());
        for bad in ["a)b", "a%b"] {
            let mut odd = project.clone();
            odd.worktrees[0].branch = Some(bad.into());
            assert_eq!(tips(&odd, &ws), HashMap::new(), "{bad}");
        }
        // A base branch gone: git fails, and each worktree's own reads fail as well.
        project.worktrees[0].branch = Some("gone".into());
        assert_eq!(tips(&project, &ws), HashMap::new());
        let expected = (0..3).map(|w| (0, w, of(&project, &project.worktrees[w], None)));
        assert_eq!(all(&[&project]), expected.collect::<Vec<_>>());
        assert_eq!(all(&[&project])[1].2, None);

        // Without a base (the main worktree detached, no trunk), only the times.
        run(&root, &["switch", "-q", "--detach"]);
        project.worktrees[0].branch = None;
        assert_eq!(tips(&project, &ws).get("ahead"), Some(&tip(LATER, None)));
        assert_eq!(
            all(&[&project]),
            [
                (0, 0, status((0, 0, 0), None)),
                (0, 1, later(None)),
                (0, 2, status((0, 0, 0), None)),
            ]
        );
        // A jj repository's trunk (28.26) is the base.
        project.trunk = Some("main".into());
        assert_eq!(
            all(&[&project]),
            [
                (0, 0, status((0, 0, 0), None)),
                (0, 1, later(Some((2, 1)))),
                (0, 2, status((0, 0, 0), Some((0, 0)))),
            ]
        );
    }

    #[test]
    fn many_branches_are_read_a_hundred_at_a_time() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, project) = branched(tmp.path());
        let names: Vec<String> = (0..=PATTERNS).map(|i| format!("b{i:03}")).collect();
        let refs: String = (names.iter())
            .map(|name| format!("create refs/heads/{name} HEAD\n"))
            .collect();
        let made = crate::git::output_with(&root, &["update-ref", "--stdin"], refs.as_bytes());
        made.unwrap();
        let asked: Vec<&str> = names.iter().map(String::as_str).collect();
        let got = tips(&project, &asked);
        let mut read: Vec<&String> = got.keys().collect();
        read.sort();
        assert_eq!(read, names.iter().collect::<Vec<_>>());
    }

    #[test]
    fn several_projects_are_read_at_once_or_only_the_worktree_asked() {
        let tmp = tempfile::tempdir().unwrap();
        let (_, project) = branched(tmp.path());
        let other = tempfile::tempdir().unwrap();
        let (_, mut second) = branched(other.path());
        second.worktrees.truncate(2);
        let expected = |p| vec![(p, 0, status((0, 0, 0), None)), (p, 1, later(Some((2, 1))))];
        let mut both = expected(0);
        both.push((0, 2, status((0, 0, 0), Some((0, 0)))));
        both.extend(expected(1));
        assert_eq!(all(&[&project, &second]), both);
        // `fill` gives them to the projects.
        let (mut first, mut two) = (project.clone(), second.clone());
        fill(vec![&mut first, &mut two]);
        let filled: Vec<_> = (first.worktrees.iter().map(|w| (0, w)))
            .chain(two.worktrees.iter().map(|w| (1, w)))
            .collect();
        let got: Vec<_> = filled.iter().map(|(p, w)| (*p, w.status.clone())).collect();
        let want: Vec<_> = both.iter().map(|(p, _, s)| (*p, s.clone())).collect();
        assert_eq!(got, want);

        // Only the worktree at a path, with its changes already counted.
        let counted = Totals {
            files: 9,
            added: 8,
            removed: 7,
        };
        let path = second.worktrees[1].path.clone();
        let only = statuses(&[&project, &second], Some((&path, Some(counted))));
        let only: Vec<_> = (only.into_iter())
            .map(|(p, i, w, s)| (p, i, w.path.clone(), s))
            .collect();
        assert_eq!(
            only,
            [(
                1,
                1,
                path.clone(),
                later(Some((2, 1))).map(|s| WorktreeStatus {
                    changes: 9,
                    added: 8,
                    removed: 7,
                    ..s
                })
            )]
        );
        // A path of none: nothing.
        assert!(statuses(&[&project], Some((&path, None))).is_empty());
    }

    #[test]
    fn a_for_each_ref_line_is_a_branch_its_time_and_its_counts() {
        let out = b"refs/heads/a 17 2 1\nrefs/heads/b/c 18 0 0\nrefs/tags/t 1 0 0\n\
            refs/heads/x 1 2\nrefs/heads/y z 0 0\nrefs/heads/z 5\nrefs/heads/w\n";
        let tip = |seconds, counts| Tip { seconds, counts };
        assert_eq!(
            parse_tips(out, true),
            HashMap::from([
                ("a".to_owned(), tip(17, Some((2, 1)))),
                ("b/c".to_owned(), tip(18, Some((0, 0)))),
            ])
        );
        assert_eq!(
            parse_tips(out, false),
            HashMap::from([("z".to_owned(), tip(5, None))])
        );
    }

    #[test]
    fn the_work_is_shared_by_at_most_the_workers_and_answered_in_order() {
        use std::sync::{Condvar, Mutex};
        // Each item waits (a while at most) until two run at once: they did.
        let running = (Mutex::new((0usize, 0usize)), Condvar::new());
        let work = |item: &usize| {
            let (lock, wake) = &running;
            let mut now = lock.lock().unwrap();
            now.0 += 1;
            now.1 = now.1.max(now.0);
            wake.notify_all();
            let wait = Duration::from_secs(5);
            let (mut now, _) = wake.wait_timeout_while(now, wait, |n| n.1 < 2).unwrap();
            now.0 -= 1;
            item * 10
        };
        let items: Vec<usize> = (0..7).collect();
        assert_eq!(parallel(&items, 2, work), [0, 10, 20, 30, 40, 50, 60]);
        assert_eq!(
            running.0.lock().unwrap().1,
            2,
            "two at most, and two at once"
        );
        // One worker does it all, alone.
        let alone = AtomicUsize::new(0);
        let one = parallel(&items, 1, |item| {
            assert_eq!(alone.fetch_add(1, Ordering::SeqCst), 0);
            alone.fetch_sub(1, Ordering::SeqCst);
            *item
        });
        assert_eq!(one, items);
        // No work: nothing (one copy of the work with the call above, so it runs whole).
        let ident = |item: &usize| *item;
        assert_eq!(parallel(&items, 3, ident), items);
        assert!(parallel(&items[..0], 4, ident).is_empty());
        // A thread the system refuses is no panic: those started do the work, and with none
        // started the calling thread does.
        let caller = std::thread::current().id();
        // Which thread did each index, in the order they were done.
        let shared = |start: &Start<'_>| {
            let done = Mutex::new(Vec::new());
            let each = |i: usize| done.lock().unwrap().push((i, std::thread::current().id()));
            share(7, 3, start, &each);
            let mut done = done.into_inner().unwrap();
            done.sort_by_key(|(i, _)| *i);
            done
        };
        let refused: &Start<'_> = &|_, _| false;
        let here = shared(refused);
        assert_eq!(here, (0..7).map(|i| (i, caller)).collect::<Vec<_>>());
        let given = AtomicUsize::new(0);
        let one: &Start =
            &|scope, job| given.fetch_add(1, Ordering::SeqCst) == 0 && start(scope, job);
        let ids = shared(one);
        assert_eq!(ids.iter().map(|(i, _)| *i).collect::<Vec<_>>(), items);
        let threads: std::collections::HashSet<_> = ids.iter().map(|(_, t)| *t).collect();
        assert_eq!(threads.len(), 1);
        assert!(!threads.contains(&caller));
        assert_eq!(given.load(Ordering::SeqCst), 3, "each worker asked for");
        // As many workers as cores, never more than the work.
        let cores = std::thread::available_parallelism().unwrap().get();
        assert_eq!((workers(0), workers(1), workers(usize::MAX)), (0, 1, cores));
    }

    #[test]
    fn lines_are_counted_against_head_as_the_changes_total_them() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        run(dir, &["init", "-q", "-b", "main"]);
        std::fs::write(dir.join("m"), "1\n2\n3\n").unwrap();
        std::fs::write(dir.join("d"), "x\ny\n").unwrap();
        std::fs::write(dir.join("t"), b"\0a").unwrap();
        run(dir, &["add", "."]);
        run(dir, &["commit", "-q", "-m", "c"]);
        let totals = |files, added, removed| Totals {
            files,
            added,
            removed,
        };
        // A clean worktree.
        assert_eq!(count(dir).unwrap(), Totals::default());

        // Modified (one line changed, one added), deleted, untracked (three lines, the last
        // unterminated), and binary files, tracked or not, which add no lines.
        std::fs::write(dir.join("m"), "1\nX\n3\n4\n").unwrap();
        std::fs::remove_file(dir.join("d")).unwrap();
        std::fs::write(dir.join("u"), "a\nb\nc").unwrap();
        std::fs::write(dir.join("t"), b"\0b").unwrap();
        std::fs::write(dir.join("bin"), b"\0\x01").unwrap();
        assert_eq!(count(dir).unwrap(), totals(5, 5, 3));
        // Staged or not, the same: against HEAD.
        run(dir, &["add", "m"]);
        assert_eq!(count(dir).unwrap(), totals(5, 5, 3));
        // What the Changes panel totals against HEAD.
        let listed = changes::list(dir, None, &crate::git::FiltersOff::NONE).unwrap();
        let panel = totals(listed.changed, listed.added, listed.removed);
        assert_eq!(panel, totals(5, 5, 3));
        let status = read(dir, None, None, None).unwrap();
        assert_eq!((status.changes, status.added, status.removed), (5, 5, 3));
    }

    #[test]
    fn a_failed_diff_keeps_the_status_without_lines() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        run(dir, &["init", "-q", "-b", "main"]);
        commit(dir, "m");
        std::fs::write(dir.join("m"), "changed\n").unwrap();
        std::fs::write(dir.join("u"), "a\nb\n").unwrap();
        // `git status` compares object ids; `git diff` must read the old blob, now gone.
        let blob = crate::git::output(dir, &["rev-parse", "HEAD:m"], &[0]).unwrap();
        let blob = String::from_utf8(blob).unwrap();
        let (fan, rest) = blob.trim().split_at(2);
        std::fs::remove_file(dir.join(".git/objects").join(fan).join(rest)).unwrap();
        assert!(git(dir, &changes::numstat("HEAD")).is_err());

        // The files are still counted, and the rest of the status is kept.
        assert_eq!(read(dir, None, None, None).ok(), status((2, 0, 0), None));
    }

    #[test]
    fn a_repository_without_commits_has_no_status() {
        let tmp = tempfile::tempdir().unwrap();
        run(tmp.path(), &["init", "-q"]);
        let err = read(tmp.path(), None, None, None).unwrap_err().to_string();
        assert!(err.starts_with("git log"), "{err}");
    }

    #[test]
    fn git_output_must_hold_exactly_the_numbers_asked() {
        assert_eq!(numbers::<2>(b"2\t1\n").unwrap(), [2, 1]);
        assert_eq!(numbers::<1>(b"17\n").unwrap(), [17]);
        let err = numbers::<2>(b"2\n").unwrap_err();
        assert_eq!(err.to_string(), r#"unexpected git output: "2""#);
        assert!(numbers::<1>(b"x").is_err());
        assert!(numbers::<1>(b"-1").is_err());
    }

    #[test]
    fn only_a_different_status_counts_as_changed() {
        let mut sent = Sent::default();
        assert!(sent.changed("/w", &None), "new");
        assert!(!sent.changed("/w", &None));
        assert!(sent.changed("/w", &status((1, 1, 0), None)));
        assert!(!sent.changed("/w", &status((1, 1, 0), None)));
        assert!(sent.changed("/w", &status((2, 1, 0), None)));
        // The same files with other lines.
        assert!(sent.changed("/w", &status((2, 3, 0), None)));
        assert!(sent.changed("/w", &status((2, 3, 1), None)));
        assert!(sent.changed("/x", &status((2, 3, 1), None)), "another path");
        // What was sent last, or nothing yet.
        assert_eq!(sent.get("/x"), Some(status((2, 3, 1), None)));
        assert_eq!(sent.get("/y"), None);
    }
}

//! Git worktrees following Claude Code's convention: `<repo>/.claude/worktrees/<name>`
//! on branch `worktree-<name>`. Git always runs as the `git` executable with separate arguments.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Map, Value};

use crate::cow;
use crate::git::{self, Stdout};
use crate::paths::canonical;

/// Largest hook payload accepted on stdin.
pub const HOOK_INPUT_LIMIT: u64 = 64 * 1024;
/// Largest project settings file inspected for a competing `WorktreeCreate` hook.
const SETTINGS_LIMIT: u64 = 1024 * 1024;
/// Where Claude Code (and Hive) put worktrees, relative to the main worktree.
pub const WORKTREES_DIR: &str = ".claude/worktrees";

/// Git's setting that turns the repository's hooks off.
const NO_HOOKS: &str = "core.hooksPath=/dev/null";

/// `root`'s [`WORKTREES_DIR`], with the system's separators: on Windows a `/` in it would
/// make the path differ from the one git lists.
pub fn worktrees_dir(root: &Path) -> PathBuf {
    root.join(".claude").join("worktrees")
}
const INCLUDE_FILE: &str = ".worktreeinclude";
/// Most bytes of branch names listed for the app; a repository with more is cut short.
const BRANCHES_LIMIT: usize = 1024 * 1024;
/// Most bytes read from one git command's stdout.
const OUTPUT_LIMIT: u64 = 67_108_864; // 64 MiB
/// The longest `git fetch` of a remote base may take before the worktree starts from the
/// last fetched copy (13.2).
const FETCH_TIME: Duration = Duration::from_secs(30);
/// The longest each step of making or removing a worktree may take that goes through all its
/// files: `git worktree add` (its checkout, filters such as LFS', the `post-checkout` hook),
/// listing the files `.worktreeinclude` copies, `git worktree remove`. As long as a commit
/// (`commit::COMMIT_TIME`): its hooks may install dependencies.
pub const CHECKOUT_TIME: Duration = Duration::from_secs(300);
/// Longest branch name taken from outside Hive (a pull request's, 17.24).
pub const BRANCH_LIMIT: usize = 255;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    /// Short branch name; `None` when detached or bare.
    pub branch: Option<String>,
    pub bare: bool,
    /// Its directory is gone; git keeps it until `git worktree prune`.
    pub prunable: bool,
}

impl fmt::Display for Worktree {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let branch = match (&self.branch, self.bare) {
            (Some(branch), _) => branch,
            (None, true) => "(bare)",
            (None, false) => "(detached)",
        };
        write!(f, "{}\t{branch}", self.path.display())
    }
}

/// Same rule as the app's dialog: `^[a-z0-9][a-z0-9._-]*$`.
pub fn validate_name(name: &str) -> io::Result<()> {
    let allowed = |b: &u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    let valid = name.as_bytes().first().is_some_and(allowed)
        && name.bytes().all(|b| allowed(&b) || b"._-".contains(&b));
    if valid {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "invalid worktree name {name:?}: use lowercase letters, digits, '.', '_' and '-', starting with a letter or digit"
    )))
}

/// A new worktree and what the CLI reports about it on stderr.
#[derive(Debug, PartialEq, Eq)]
pub struct Created {
    pub path: PathBuf,
    /// e.g. a competing `WorktreeCreate` hook or the `.worktreeinclude` files copied.
    pub notes: Vec<String>,
}

/// The folder (relative to the main worktree) and branch the worktree `name` gets.
/// An empty name shows as `<name>`.
pub fn planned(name: &str) -> (String, String) {
    let name = if name.is_empty() { "<name>" } else { name };
    (
        format!("{WORKTREES_DIR}/{name}/"),
        format!("worktree-{name}"),
    )
}

/// Refuses `root`'s worktrees folder when `.claude` or `.claude/worktrees` is there but is not
/// a real folder (a symlink, a junction, a file): git follows a link, so a cloned repository
/// that tracks one would put its worktrees, and the `.worktreeinclude` copies, wherever it
/// leads (32.12). Each part is looked at without following it; a missing one is fine (git makes
/// it). A link above `root` is the root's own path, not the repository's.
pub fn check_worktrees_dir(root: &Path) -> io::Result<()> {
    let mut dir = root.to_path_buf();
    for part in [".claude", "worktrees"] {
        dir.push(part);
        match dir.symlink_metadata() {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => {
                return Err(io::Error::other(format!(
                    "{} is a link or not a folder: worktrees stay inside the repository; remove it or make it a folder",
                    dir.display()
                )));
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(err) => {
                return Err(io::Error::new(
                    err.kind(),
                    format!("{}: {err}", dir.display()),
                ));
            }
        }
    }
    Ok(())
}

/// Refuses an invalid name, a worktrees folder [`check_worktrees_dir`] refuses, or a name whose
/// folder already exists under `root` (the main worktree). Returns the worktree's path. Git
/// refuses an existing branch later.
pub fn check_name(root: &Path, name: &str) -> io::Result<PathBuf> {
    validate_name(name)?;
    check_worktrees_dir(root)?;
    let path = worktrees_dir(root).join(name);
    if path.symlink_metadata().is_ok() {
        return Err(io::Error::other(format!(
            "worktree {name:?} already exists at {}",
            path.display()
        )));
    }
    Ok(path)
}

/// Local and remote branches, and the branch checked out where git runs.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Branches {
    pub local: Vec<String>,
    pub remote: Vec<String>,
    pub current: Option<String>,
}

/// Parses `git for-each-ref --format=%(HEAD)%(refname) refs/heads refs/remotes`: one ref
/// per line, prefixed by `*` for the checked-out branch. Remote `HEAD` symrefs are skipped
/// and at most [`BRANCHES_LIMIT`] bytes of names are kept.
pub fn parse_branches(out: &[u8]) -> Branches {
    let mut branches = Branches::default();
    let mut budget = BRANCHES_LIMIT;
    for line in String::from_utf8_lossy(out).lines() {
        let (current, refname) = match line.strip_prefix('*') {
            Some(refname) => (true, refname),
            None => (false, line.trim_start()),
        };
        let (list, name) = if let Some(name) = refname.strip_prefix("refs/heads/") {
            (&mut branches.local, name)
        } else if let Some(name) = refname.strip_prefix("refs/remotes/")
            && !name.ends_with("/HEAD")
        {
            (&mut branches.remote, name)
        } else {
            continue;
        };
        let Some(left) = budget.checked_sub(name.len()) else {
            break;
        };
        budget = left;
        if current {
            branches.current = Some(name.to_owned());
        }
        list.push(name.to_owned());
    }
    branches
}

/// The branches of the repository at `root`; `current` is the one checked out there.
pub fn branches(root: &Path) -> io::Result<Branches> {
    let args = [
        "for-each-ref",
        "--format=%(HEAD)%(refname)",
        "refs/heads",
        "refs/remotes",
    ];
    git::output(root, &args, &[0]).map(|out| parse_branches(&out))
}

/// The bookmarks jj's default `trunk()` looks for, in its order: a colocated jj repository's
/// detached main worktree is compared through the first of them that git has (28.26).
const TRUNKS: [&str; 3] = ["main", "master", "trunk"];

/// Parses `git for-each-ref --format=%(refname)` of [`TRUNKS`]: the first one listed exactly
/// (a pattern also lists the refs below it, such as `refs/heads/main/x`).
pub fn parse_trunk(out: &[u8]) -> Option<String> {
    let names: Vec<&[u8]> = out
        .split(|&b| b == b'\n')
        .filter_map(|line| line.strip_prefix(b"refs/heads/"))
        .collect();
    let found = TRUNKS.into_iter().find(|t| names.contains(&t.as_bytes()));
    found.map(str::to_owned)
}

/// The first of [`TRUNKS`] that is a branch of the repository at `root`, never running jj.
/// Git gets [`git::TIME_LIMIT`]: projects are listed while the agents lock is held (9.13).
pub fn trunk(root: &Path) -> io::Result<Option<String>> {
    let refs = TRUNKS.map(|t| format!("refs/heads/{t}"));
    let mut args = vec!["for-each-ref", "--format=%(refname)"];
    args.extend(refs.iter().map(String::as_str));
    git::output_within(root, &args, &[0], git::TIME_LIMIT).map(|out| parse_trunk(&out))
}

/// Parses `git worktree list --porcelain -z`.
pub fn parse_porcelain(out: &[u8]) -> Vec<Worktree> {
    let mut list: Vec<Worktree> = Vec::new();
    for field in out.split(|&b| b == 0) {
        if let Some(path) = field.strip_prefix(b"worktree ") {
            list.push(Worktree {
                path: git::os_string(path).into(),
                branch: None,
                bare: false,
                prunable: false,
            });
        } else if let Some(current) = list.last_mut() {
            if let Some(branch) = field.strip_prefix(b"branch ") {
                let branch = branch.strip_prefix(b"refs/heads/").unwrap_or(branch);
                current.branch = Some(String::from_utf8_lossy(branch).into_owned());
            } else if field == b"bare" {
                current.bare = true;
            } else if field.starts_with(b"prunable") {
                current.prunable = true;
            }
        }
    }
    list
}

/// Every worktree of the repository containing `dir`, the main one first. Git gets
/// [`git::TIME_LIMIT`]: projects are listed while the agents lock is held (9.13).
pub fn list(dir: &Path) -> io::Result<Vec<Worktree>> {
    let args = ["worktree", "list", "--porcelain", "-z"];
    git::output_within(dir, &args, &[0], git::TIME_LIMIT).map(|out| parse_porcelain(&out))
}

/// What a new worktree is checked out on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Head<'a> {
    /// A new branch from `start` (the main worktree's HEAD when `None`).
    New {
        branch: &'a str,
        start: Option<&'a str>,
    },
    /// A local branch that already exists, as it is.
    Existing(&'a str),
    /// A commit, on no branch (38.13: an archived worktree that was on none).
    Detached(&'a str),
}

/// Creates the worktree `name` for the repository containing `dir` (even from inside a
/// linked worktree). The CLI and the app's dialog both come here (#33), each after
/// [`fetch_base`].
pub fn create(dir: &Path, name: &str, base: Option<&str>) -> io::Result<Created> {
    let branch = format!("worktree-{name}");
    create_on(
        dir,
        name,
        Head::New {
            branch: &branch,
            start: base,
        },
    )
}

/// [`create`] with the worktree `name` on `head` (17.24: a pull request's or an issue's
/// branch, checked with [`check_branch`] first).
pub fn create_on(dir: &Path, name: &str, head: Head) -> io::Result<Created> {
    create_within(dir, name, head, CHECKOUT_TIME)
}

/// [`create_on`], each step through the worktree's files within `time`.
fn create_within(dir: &Path, name: &str, head: Head, time: Duration) -> io::Result<Created> {
    validate_name(name)?;
    if let Head::New {
        start: Some(base), ..
    } = head
        && base.starts_with('-')
    {
        return Err(io::Error::other(format!("invalid base branch {base:?}")));
    }
    let root = main_root(dir)?;
    let path = check_name(&root, name)?;
    let mut notes: Vec<String> = own_create_hooks(&root)
        .into_iter()
        .map(|file| {
            format!(
                "warning: {file} defines its own WorktreeCreate hook; it will compete with Hive's"
            )
        })
        .collect();
    notes.extend(add_at(&root, &path, head, time, None)?);
    Ok(Created { path, notes })
}

/// What makes the files of a new worktree in the place of git's checkout.
pub struct Fill<'a> {
    /// Asked right before git makes the worktree: an error stops it.
    pub ready: &'a dyn Fn() -> io::Result<()>,
    /// Makes the files in the worktree's folder.
    pub files: &'a dyn Fn(&Path) -> io::Result<()>,
}

/// Makes the worktree `path` (where nothing is) of the repository whose main worktree is `root`
/// on `head`, with the files `.worktreeinclude` names when it is inside `root`, each step within
/// `time`. With `fill` (38.13: an archived worktree's files), git checks nothing out, so none of
/// the repository's filters nor its hooks runs, and `fill` makes its files. What
/// fails leaves nothing behind ([`undo`]). Answers what to tell.
pub fn add_at(
    root: &Path,
    path: &Path,
    head: Head,
    time: Duration,
    fill: Option<Fill>,
) -> io::Result<Vec<String>> {
    if let Head::New { branch, .. } | Head::Existing(branch) = head
        && branch.starts_with('-')
    {
        return Err(io::Error::other(format!("invalid branch {branch:?}")));
    }
    // They are never copied out of the project (32.12).
    let inside = path.starts_with(root);
    let included = inside.then(|| included_files(root, time)).transpose()?;
    let mut args = Vec::new();
    // One of them runs for each ref made, whatever is checked out.
    args.extend(fill.iter().flat_map(|_| ["-c", NO_HOOKS].map(OsStr::new)));
    args.extend(["worktree", "add"].map(OsStr::new));
    args.extend(fill.iter().map(|_| OsStr::new("--no-checkout")));
    match head {
        // `-b` refuses an existing branch.
        Head::New { branch, start } => {
            args.extend([OsStr::new("-b"), OsStr::new(branch), path.as_os_str()]);
            args.extend(start.map(OsStr::new));
        }
        Head::Existing(branch) => args.extend([path.as_os_str(), OsStr::new(branch)]),
        Head::Detached(commit) => {
            args.extend([OsStr::new("--detach"), path.as_os_str(), OsStr::new(commit)])
        }
    }
    let branch = match head {
        Head::New { branch, .. } | Head::Existing(branch) => Some(branch),
        Head::Detached(_) => None,
    };
    // The commit the branch `-b` makes starts on, when that branch is known not to be there
    // yet: only then is it deleted when the create fails, and only while it is still there (a
    // branch of the user's that `-b` refuses, or one moved since, is never touched).
    let made = match head {
        Head::New { branch, start } if !has_branch(root, branch) => {
            commit_of(root, start.unwrap_or("HEAD"))
        }
        _ => None,
    };
    let undone = || match undo(root, path, branch, made.as_deref(), time) {
        true => "what it had made was undone".to_owned(),
        false => format!(
            "what it had made could not all be undone: see {} and the branch {}",
            path.display(),
            branch.unwrap_or("(none)")
        ),
    };
    fill.as_ref().map_or(Ok(()), |fill| (fill.ready)())?;
    if let Err(err) = git::run_within(root, &args, &[], &[0], OUTPUT_LIMIT, time) {
        if err.kind() != io::ErrorKind::TimedOut {
            return Err(err);
        }
        // Stopped past its time, git leaves what it had made: the branch, and the worktree
        // with what it checked out (locked as "initializing" until its checkout is done).
        let undone = undone();
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!("{err} (a hook or a filter of the repository may hang); {undone}"),
        ));
    }
    let mut notes = Vec::new();
    let copy = |included: Vec<u8>| copy_included(&cow::System, root, path, &included);
    match included.map_or(Ok(0), copy) {
        Ok(0) => {}
        Ok(copied) => notes.push(copied_note(copied)),
        Err(err) => {
            undo(root, path, branch, made.as_deref(), time);
            return Err(err);
        }
    }
    if let Some(Err(err)) = fill.map(|fill| (fill.files)(path)) {
        let undone = undone();
        return Err(io::Error::new(err.kind(), format!("{err}; {undone}")));
    }
    Ok(notes)
}

/// The commit `rev` names in the repository at `root`, if git can tell.
pub fn commit_of(root: &Path, rev: &str) -> Option<String> {
    let rev = format!("{rev}^{{commit}}");
    let out = git::output(root, &["rev-parse", "--verify", "--quiet", &rev], &[0]).ok()?;
    Some(String::from_utf8_lossy(&out).trim().to_owned())
}

/// Undoes what [`create_on`] began at `path` on `branch`, so a failed create leaves nothing
/// behind: the worktree, only when git lists it there on that branch (removed even when git
/// left it locked: `--force` twice), then the branch, when it was `made` on that commit and is
/// still there (as `review::discard` deletes one). Each step within its own limit; a step that
/// fails keeps what follows. Whether it is all undone: nothing is left at `path` (git stopped
/// before the worktree's `HEAD` named the branch leaves a folder it does not list there).
fn undo(
    root: &Path,
    path: &Path,
    branch: Option<&str>,
    made: Option<&str>,
    time: Duration,
) -> bool {
    let force = OsStr::new("--force");
    let remove = [OsStr::new("worktree"), OsStr::new("remove"), force, force];
    let remove = [&remove[..], &[path.as_os_str()]].concat();
    let removed = list(root).is_ok_and(|all| {
        let ours = all
            .iter()
            .any(|wt| wt.path == path && wt.branch.as_deref() == branch);
        !ours || git::run_within(root, &remove, &[], &[0], OUTPUT_LIMIT, time).is_ok()
    });
    let branch = branch.unwrap_or_default();
    let name = format!("refs/heads/{branch}");
    // None to delete when git was stopped before `-b` made it.
    let delete = |made| {
        let args = ["-c", NO_HOOKS, "update-ref", "-d", &name, made];
        !has_branch(root, branch) || git::output_within(root, &args, &[0], git::WRITE_TIME).is_ok()
    };
    // A branch still checked out by a worktree left behind is kept.
    let deleted = removed && made.is_none_or(delete);
    deleted && path.symlink_metadata().is_err()
}

/// Refuses a branch name from outside (GitHub's) longer than [`BRANCH_LIMIT`] or one
/// `git check-ref-format --branch` rejects or rewrites (`@{-1}` names another branch).
pub fn check_branch(dir: &Path, branch: &str) -> Result<(), String> {
    if branch.len() > BRANCH_LIMIT {
        // Not shown: it may be as long as `gh`'s whole answer.
        return Err(format!(
            "A branch name over {BRANCH_LIMIT} bytes is not accepted"
        ));
    }
    let refused = || format!("{branch:?} is not a branch name git accepts");
    match git::output(dir, &["check-ref-format", "--branch", branch], &[0]) {
        Ok(out) if out.strip_suffix(b"\n") == Some(branch.as_bytes()) => Ok(()),
        // Rewritten: `@{-1}` names another branch.
        Ok(_) => Err(refused()),
        // Refused: git exits with an error.
        Err(err) if err.kind() == io::ErrorKind::Other => Err(refused()),
        // Git did not run, or not in time: what happened, not a verdict on the name.
        Err(err) => Err(err.to_string()),
    }
}

/// Whether the repository at `dir` has the local branch `branch` (no when git cannot tell:
/// creating the worktree then says why).
pub fn has_branch(dir: &Path, branch: &str) -> bool {
    let name = format!("refs/heads/{branch}");
    let args = ["rev-parse", "--verify", "--quiet", &name];
    git::output(dir, &args, &[0, 1]).is_ok_and(|out| !out.is_empty())
}

/// The remote and branch of `base` when it is `<remote>/<branch>` for one of `remotes` (as
/// `git remote` prints them; the longest one when several fit, a remote name may hold a
/// `/`). Never a branch with a `:`, which would make the refspec write a local ref.
fn remote_branch<'a>(remotes: &'a str, base: &'a str) -> Option<(&'a str, &'a str)> {
    remotes
        .lines()
        .filter_map(|remote| Some((remote, base.strip_prefix(remote)?.strip_prefix('/')?)))
        .filter(|(_, branch)| !branch.is_empty() && !branch.contains(':'))
        .max_by_key(|(remote, _)| remote.len())
}

/// `WSLENV` (the service's `current` one) plus what keeps a Windows credential helper from
/// asking: under WSL, Git Credential Manager is a Windows program and sees only the
/// variables `WSLENV` lists.
fn wslenv(current: Option<OsString>) -> OsString {
    let mut list = current.unwrap_or_default();
    if !list.is_empty() {
        list.push(":");
    }
    list.push("GIT_TERMINAL_PROMPT:GCM_INTERACTIVE");
    list
}

/// Gives a git command that reaches a remote (a fetch, a push, 27.6) `env` (a space's
/// identity and GitHub token, 9.30) and keeps it, and any credential helper, from asking: the
/// service has no terminal to answer in.
pub fn quiet<'a>(
    command: &'a mut std::process::Command,
    env: &[(&str, String)],
) -> &'a mut std::process::Command {
    command
        .envs(env.iter().cloned())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("WSLENV", wslenv(std::env::var_os("WSLENV")))
}

/// When `base` is a remote-tracking branch of the repository holding `dir`, fetches it so a
/// worktree made next starts from its latest commit ([`fetch`] of that one branch). A
/// failure does not stop the creation: it is a note, and the worktree starts from the last
/// fetched copy. Run before [`create`], outside any lock.
pub fn fetch_base(dir: &Path, base: &str, env: &[(&str, String)]) -> Option<String> {
    let remotes = git::output(dir, &["remote"], &[0]).ok()?;
    let remotes = String::from_utf8_lossy(&remotes);
    let (remote, branch) = remote_branch(&remotes, base)?;
    // Fully named, so the branch is never read as an option, `+` (force) or `^` (negative).
    let refspec = format!("refs/heads/{branch}");
    let err = fetch(dir, remote, &refspec, env).err()?.to_string();
    // Git's own first line, without the command (no name holds a space).
    let why = err
        .split_once(" failed: ")
        .map_or(err.as_str(), |(_, why)| why);
    let why = why.lines().next().unwrap_or_default();
    Some(format!(
        "could not fetch {base}: {why}; created from the last fetched copy"
    ))
}

/// `git fetch --no-tags -- <remote> <refspec>` in `dir` with `env` (a space's identity and
/// GitHub token, 9.30), never prompting, within [`FETCH_TIME`].
pub fn fetch(dir: &Path, remote: &str, refspec: &str, env: &[(&str, String)]) -> io::Result<()> {
    let args = ["fetch", "--no-tags", "--", remote, refspec].map(OsStr::new);
    let mut command = git::command(dir)?;
    quiet(command.args(args), env);
    let keep = Stdout::Max(OUTPUT_LIMIT);
    git::limited(command, "git", &args, &[], &[0], keep, FETCH_TIME).map(drop)
}

fn copied_note(copied: usize) -> String {
    let files = if copied == 1 { "file" } else { "files" };
    format!("copied {copied} {files} listed in {INCLUDE_FILE}")
}

/// Removes the worktree `name` with `git worktree remove` (refused if it has changes, when
/// [`check_worktrees_dir`] refuses the folder, or unless git lists a worktree at exactly
/// `.claude/worktrees/<name>`, not a link: git would follow one). Its branch is kept.
pub fn remove(dir: &Path, name: &str) -> io::Result<()> {
    validate_name(name)?;
    let root = main_root(dir)?;
    check_worktrees_dir(&root)?;
    let path = worktrees_dir(&root).join(name);
    no_link(&path)?;
    if !list(&root)?.iter().any(|wt| wt.path == path) {
        return Err(io::Error::other(format!(
            "{} is not a worktree of this repository",
            path.display()
        )));
    }
    remove_path(&root, &path, false)
}

/// Refuses a worktree named by `path` when `path` itself is a link: git, or a canonical path,
/// would follow it to another worktree (32.12).
fn no_link(path: &Path) -> io::Result<()> {
    match path.symlink_metadata() {
        Ok(meta) if meta.file_type().is_symlink() => Err(io::Error::other(format!(
            "{} is a link, not a worktree: remove it by its own name",
            path.display()
        ))),
        _ => Ok(()),
    }
}

/// Renames the Claude worktree at `path` to `name`: its folder moves to
/// `.claude/worktrees/<name>` and its branch `worktree-<old>`, if it is still on it, becomes
/// `worktree-<name>`. A failed branch rename moves the folder back. Returns the new path.
pub fn rename(root: &Path, path: &Path, name: &str) -> io::Result<PathBuf> {
    let to = check_name(root, name)?;
    let old = path.file_name().unwrap_or_default().to_string_lossy();
    let branch = format!("worktree-{old}");
    let on_branch = list(root)?
        .iter()
        .any(|wt| wt.path == path && wt.branch.as_deref() == Some(branch.as_str()));
    // A move renames one folder and the branch one ref: neither goes through the files.
    let run =
        |args: &[&OsStr]| git::run_within(root, args, &[], &[0], OUTPUT_LIMIT, git::WRITE_TIME);
    let [worktree, mv] = ["worktree", "move"].map(OsStr::new);
    run(&[worktree, mv, path.as_os_str(), to.as_os_str()])?;
    if on_branch {
        let renamed = format!("worktree-{name}");
        let args = ["branch", "-m", &branch, &renamed].map(OsStr::new);
        if let Err(err) = run(&args) {
            let _ = run(&[worktree, mv, to.as_os_str(), path.as_os_str()]);
            return Err(err);
        }
    }
    Ok(to)
}

/// `WorktreeCreate` hook: creates the worktree `name` in the repository of `cwd`, or
/// reuses it when it is already a Hive worktree (`claude -w <existing>` reopens it, as
/// Claude Code does without the hook).
pub fn hook_create(payload: &Map<String, Value>) -> io::Result<Created> {
    let name = field(payload, "name")?;
    let cwd = Path::new(field(payload, "cwd")?);
    match existing(cwd, name)? {
        Some(path) => Ok(Created {
            path,
            notes: Vec::new(),
        }),
        // Never with a base: `claude -w` never waits for a fetch.
        None => create(cwd, name, None),
    }
}

/// The worktree `name` if it exists at `.claude/worktrees/<name>` on branch `worktree-<name>`,
/// never through a worktrees folder [`check_worktrees_dir`] refuses.
fn existing(dir: &Path, name: &str) -> io::Result<Option<PathBuf>> {
    validate_name(name)?;
    let root = main_root(dir)?;
    check_worktrees_dir(&root)?;
    let path = worktrees_dir(&root).join(name);
    let branch = format!("worktree-{name}");
    let ours = |wt: &Worktree| wt.path == path && wt.branch.as_deref() == Some(branch.as_str());
    Ok(list(dir)?.into_iter().find(ours).map(|wt| wt.path))
}

/// `WorktreeRemove` hook: removes `worktree_path`, which must be a worktree directly under
/// its repository's `.claude/worktrees/`, a real folder ([`check_worktrees_dir`]), and not
/// itself a link, named plainly ([`plain`]).
pub fn hook_remove(payload: &Map<String, Value>) -> io::Result<()> {
    let named = plain(field(payload, "worktree_path")?)?;
    no_link(named)?;
    let path = canonical(named).map_err(at(named))?;
    let root = main_root(&path)?;
    check_worktrees_dir(&root)?;
    if path.parent() != Some(canonical(&worktrees_dir(&root))?.as_path()) {
        return Err(io::Error::other(format!(
            "refusing to remove {}: not under {}",
            path.display(),
            worktrees_dir(&root).display()
        )));
    }
    remove_path(&root, &path, false)
}

/// `path` as a worktree's own path: refused when it ends in a separator or has a `.` or `..`
/// part, which [`no_link`] would look through (`x/` and `x/.` are where a link `x` leads).
fn plain(path: &str) -> io::Result<&Path> {
    let dots = |part: &str| matches!(part, "." | "..");
    if path.ends_with(std::path::is_separator) || path.split(std::path::is_separator).any(dots) {
        return Err(io::Error::other(format!(
            "refusing to remove {path}: name the worktree by its own path"
        )));
    }
    Ok(Path::new(path))
}

/// `git worktree remove` within [`CHECKOUT_TIME`]; without `force` a worktree with changes is
/// kept. The branch stays. Stopped past its time, git leaves the worktree registered with what
/// it had not deleted yet, and another removal finishes it.
pub fn remove_path(root: &Path, path: &Path, force: bool) -> io::Result<()> {
    let mut args = vec![OsStr::new("worktree"), OsStr::new("remove")];
    if force {
        args.push(OsStr::new("--force"));
    }
    args.push(path.as_os_str());
    git::run_within(root, &args, &[], &[0], OUTPUT_LIMIT, CHECKOUT_TIME).map(drop)
}

/// A worktree hook's JSON object input, at most [`HOOK_INPUT_LIMIT`] bytes.
pub fn read_payload(input: &mut dyn Read) -> io::Result<Map<String, Value>> {
    serde_json::from_slice(&git::read_limited(input, HOOK_INPUT_LIMIT)?)
        .map_err(|err| io::Error::other(format!("invalid hook input: {err}")))
}

fn field<'a>(payload: &'a Map<String, Value>, key: &str) -> io::Result<&'a str> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| io::Error::other(format!("hook input has no string field {key:?}")))
}

/// Whether a Claude Code settings file configures a `WorktreeCreate` hook.
pub fn has_create_hook(settings: &[u8]) -> bool {
    serde_json::from_slice::<Value>(settings)
        .ok()
        .and_then(|value| value.pointer("/hooks/WorktreeCreate")?.as_array().cloned())
        .is_some_and(|hooks| !hooks.is_empty())
}

/// Project settings files under `root` that configure their own `WorktreeCreate` hook; opened
/// as the viewer opens a file, so a FIFO there never blocks the creation (TODO 24.7).
fn own_create_hooks(root: &Path) -> Vec<&'static str> {
    [".claude/settings.json", ".claude/settings.local.json"]
        .into_iter()
        .filter(|file| {
            crate::file::open_inside(root, file)
                .ok()
                .flatten()
                .and_then(|mut f| git::read_limited(&mut f, SETTINGS_LIMIT).ok())
                .is_some_and(|settings| has_create_hook(&settings))
        })
        .collect()
}

/// The main worktree's root, from anywhere inside the repository or one of its worktrees.
pub fn main_root(dir: &Path) -> io::Result<PathBuf> {
    list(dir)?
        .into_iter()
        .next()
        .filter(|main| !main.bare)
        .map(|main| main.path)
        .ok_or_else(|| io::Error::other("a bare repository has no main worktree"))
}

/// Untracked files matched by `.worktreeinclude` (gitignore syntax) that are also
/// gitignored, as Claude Code copies them: NUL-separated paths relative to `root`.
/// Git evaluates both pattern sets, each within `time`: they go through the whole tree.
fn included_files(root: &Path, time: Duration) -> io::Result<Vec<u8>> {
    if !root.join(INCLUDE_FILE).is_file() {
        return Ok(Vec::new());
    }
    let exclude_from = format!("--exclude-from={INCLUDE_FILE}");
    let args = ["ls-files", "-z", "--others", "--ignored", &exclude_from].map(OsStr::new);
    let matching = git::run_within(root, &args, &[], &[0], OUTPUT_LIMIT, time)?;
    // Exit code 1 means none of them is ignored.
    let args = ["check-ignore", "-z", "--stdin"].map(OsStr::new);
    git::run_within(root, &args, &matching, &[0, 1], OUTPUT_LIMIT, time)
}

/// Copies `included` (from [`included_files`]) from `root` into the new worktree. Only
/// regular files are copied, never over an existing path nor through a symlink, each cloned
/// where the filesystem allows (28.9, [`cow::copy_new`]). A source is opened with no link in
/// any part of its path (`file::PlainFiles`, which keeps the last file's folders open): a
/// folder swapped for a link after git listed it fails the copy instead of reading from outside
/// the project. Returns how many were copied.
fn copy_included(
    copier: &dyn cow::Copier,
    root: &Path,
    worktree: &Path,
    included: &[u8],
) -> io::Result<usize> {
    let root = canonical(root).map_err(at(root))?;
    let real = canonical(worktree).map_err(at(worktree))?;
    if !real.starts_with(&root) {
        return Err(io::Error::other(format!(
            "refusing to copy the files listed in {INCLUDE_FILE} to {}: not inside {}",
            real.display(),
            root.display()
        )));
    }
    let mut sources = crate::file::PlainFiles::new(&root)?;
    let mut copied = 0;
    for rel in included
        .split(|&b| b == 0)
        .map(|p| PathBuf::from(git::os_string(p)))
    {
        let is_file = root
            .join(&rel)
            .symlink_metadata()
            .is_ok_and(|m| m.is_file());
        if !is_file || unsafe_target(worktree, &rel) {
            continue;
        }
        let src = sources.open(&rel).map_err(at(&root.join(&rel)))?;
        let dst = worktree.join(&rel);
        let parent = dst.parent().unwrap_or(worktree);
        std::fs::create_dir_all(parent).map_err(at(parent))?;
        cow::copy_new(copier, src, &dst).map_err(at(&dst))?;
        copied += 1;
    }
    Ok(copied)
}

/// Whether writing `rel` under `base` would overwrite something (e.g. a tracked file or
/// symlink of the base branch) or pass through a symlink, possibly out of the worktree.
fn unsafe_target(base: &Path, rel: &Path) -> bool {
    base.join(rel).symlink_metadata().is_ok()
        || rel.ancestors().skip(1).any(|dir| {
            base.join(dir)
                .symlink_metadata()
                .is_ok_and(|m| m.file_type().is_symlink())
        })
}

/// An OS error about `path`, naming it (R32.2.19), of the same kind.
fn at(path: &Path) -> impl FnOnce(io::Error) -> io::Error + '_ {
    move |err| io::Error::new(err.kind(), format!("{}: {err}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 32.19: a payload path that ends in a separator or has `.` or `..` parts is refused
    /// before it is resolved: `x/` or `x/.` would follow a link `x`.
    #[test]
    fn hook_remove_refuses_a_path_that_is_not_plain() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().display().to_string();
        let sep = std::path::MAIN_SEPARATOR;
        for path in [
            format!("{base}{sep}x{sep}"),
            format!("{base}{sep}x{sep}.{sep}y"),
            format!("{base}{sep}x{sep}..{sep}y"),
            format!("{base}{sep}x{sep}."),
            format!("{base}{sep}x{sep}.."),
            format!("{base}{sep}x/"),
        ] {
            let payload = serde_json::json!({ "worktree_path": path });
            let err = hook_remove(payload.as_object().unwrap()).unwrap_err();
            let said = format!("refusing to remove {path}: name the worktree by its own path");
            assert_eq!(err.to_string(), said, "{path:?}");
        }
        // A plain path goes on to be resolved (here: there is nothing).
        let payload = serde_json::json!({ "worktree_path": format!("{base}{sep}x") });
        let err = hook_remove(payload.as_object().unwrap()).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound, "{err}");
    }

    #[test]
    fn names_follow_the_dialog_rule() {
        for name in ["a", "0", "feat-1", "a.b_c-d", "9lives"] {
            assert!(validate_name(name).is_ok(), "{name}");
        }
        for name in ["", "A", "-a", ".a", "_a", "a/b", "aB", "a b", "a..\n", "é"] {
            let err = validate_name(name).unwrap_err();
            assert!(err.to_string().contains("invalid worktree name"), "{name}");
        }
    }

    #[test]
    fn porcelain_is_parsed() {
        let out = b"worktree /repo\0HEAD 1111\0branch refs/heads/main\0\0\
worktree /repo/.claude/worktrees/a b\0HEAD 2222\0detached\0locked\0\0\
worktree /repo/.claude/worktrees/c\0HEAD 3333\0branch refs/heads/worktree-c\0prunable gone\0\0";
        let list = parse_porcelain(out);
        assert_eq!(
            list,
            vec![
                Worktree {
                    path: "/repo".into(),
                    branch: Some("main".into()),
                    bare: false,
                    prunable: false
                },
                Worktree {
                    path: "/repo/.claude/worktrees/a b".into(),
                    branch: None,
                    bare: false,
                    prunable: false
                },
                Worktree {
                    path: "/repo/.claude/worktrees/c".into(),
                    branch: Some("worktree-c".into()),
                    bare: false,
                    prunable: true
                },
            ]
        );
        // Shown with the system's separator.
        let native = |text: &str| text.replace('/', std::path::MAIN_SEPARATOR_STR);
        assert_eq!(list[0].to_string(), native("/repo\tmain"));
        assert_eq!(
            list[1].to_string(),
            native("/repo/.claude/worktrees/a b\t(detached)")
        );
    }

    #[test]
    fn bare_porcelain_and_stray_fields() {
        let list = parse_porcelain(b"branch refs/heads/x\0worktree /r.git\0bare\0\0");
        let bare = Worktree {
            path: "/r.git".into(),
            branch: None,
            bare: true,
            prunable: false,
        };
        assert_eq!(list, vec![bare.clone()]);
        assert_eq!(bare.to_string(), "/r.git\t(bare)");
        assert_eq!(
            parse_porcelain(b"worktree /r\0branch other/x\0")[0].branch,
            Some("other/x".into())
        );
        assert_eq!(parse_porcelain(b""), vec![]);
    }

    #[test]
    fn create_hook_is_detected_in_settings() {
        assert!(has_create_hook(
            br#"{"hooks":{"WorktreeCreate":[{"hooks":[{"type":"command","command":"x"}]}]}}"#
        ));
        assert!(!has_create_hook(br#"{"hooks":{"WorktreeCreate":[]}}"#));
        assert!(!has_create_hook(br#"{"hooks":{"WorktreeRemove":[{}]}}"#));
        assert!(!has_create_hook(br#"{"hooks":{"WorktreeCreate":"x"}}"#));
        assert!(!has_create_hook(b"not json"));
    }

    #[test]
    fn settings_files_up_to_one_mib_are_inspected() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join(".claude")).unwrap();
        let hook = r#""hooks":{"WorktreeCreate":[{"hooks":[{"type":"command","command":"x"}]}]}"#;
        // Padded with spaces to an exact size: a big settings file is still read whole.
        let settings = |size: u64| {
            let mut body = format!("{{{hook}}}");
            body.push_str(&" ".repeat(size as usize - body.len()));
            body
        };
        let write = |file: &str, size: u64| {
            std::fs::write(tmp.path().join(".claude").join(file), settings(size)).unwrap();
        };
        write("settings.json", SETTINGS_LIMIT);
        write("settings.local.json", SETTINGS_LIMIT + 1);
        assert_eq!(own_create_hooks(tmp.path()), vec![".claude/settings.json"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_fifo_for_a_settings_file_is_skipped_at_once() {
        let tmp = tempfile::tempdir().unwrap();
        let claude = tmp.path().join(".claude");
        std::fs::create_dir(&claude).unwrap();
        let hook = r#"{"hooks":{"WorktreeCreate":[{"hooks":[{"type":"command","command":"x"}]}]}}"#;
        std::fs::write(claude.join("settings.json"), hook).unwrap();
        let fifo = claude.join("settings.local.json");
        nix::unistd::mkfifo(&fifo, nix::sys::stat::Mode::S_IRWXU).unwrap();
        // On another thread, so a blocking open fails the test instead of hanging it.
        let (tx, rx) = std::sync::mpsc::channel();
        let root = tmp.path().to_path_buf();
        std::thread::spawn(move || tx.send(own_create_hooks(&root)).unwrap());
        let found = rx.recv_timeout(Duration::from_secs(10));
        assert_eq!(found, Ok(vec![".claude/settings.json"]));
    }

    #[test]
    fn branches_are_parsed() {
        let out = b"*refs/heads/main\n refs/heads/feat/x\n refs/remotes/origin/HEAD\n\
 refs/remotes/origin/main\n refs/tags/v1\n";
        let branches = parse_branches(out);
        assert_eq!(
            branches,
            Branches {
                local: vec!["main".into(), "feat/x".into()],
                remote: vec!["origin/main".into()],
                current: Some("main".into()),
            }
        );
        assert_eq!(parse_branches(b""), Branches::default());
    }

    #[test]
    fn the_trunk_is_the_first_of_main_master_and_trunk() {
        let trunk = |out: &[u8]| parse_trunk(out);
        assert_eq!(
            trunk(b"refs/heads/main\nrefs/heads/master\n"),
            Some("main".into())
        );
        assert_eq!(
            trunk(b"refs/heads/trunk\nrefs/heads/master\n"),
            Some("master".into())
        );
        assert_eq!(trunk(b"refs/heads/trunk\n"), Some("trunk".into()));
        // Only an exact name: a pattern also lists the refs below it.
        assert_eq!(trunk(b"refs/heads/main/x\nrefs/remotes/main\n"), None);
        assert_eq!(trunk(b""), None);
        // A git that fails is an error, which the listing reads as no trunk.
        let tmp = tempfile::tempdir().unwrap();
        let missing = tmp.path().join("missing");
        assert!(super::trunk(&missing).is_err());
    }

    #[test]
    fn branch_names_are_size_limited() {
        let name = "b".repeat(1000);
        let out: String = (0..BRANCHES_LIMIT / 1000 + 5)
            .map(|_| format!(" refs/heads/{name}\n"))
            .collect();
        let branches = parse_branches(out.as_bytes());
        assert_eq!(branches.local.len(), BRANCHES_LIMIT / 1000);
        // A big repository (5000 remote branches) is listed whole.
        let out: String = (0..5000)
            .map(|i| format!(" refs/remotes/origin/renovate/dependency-{i:05}\n"))
            .collect();
        assert_eq!(parse_branches(out.as_bytes()).remote.len(), 5000);
        // Exactly at the limit is kept.
        let out = format!(" refs/heads/{}\n", "b".repeat(BRANCHES_LIMIT));
        assert_eq!(parse_branches(out.as_bytes()).local.len(), 1);
    }

    #[test]
    fn planned_folder_and_branch() {
        assert_eq!(
            planned("fix-a"),
            (".claude/worktrees/fix-a/".into(), "worktree-fix-a".into())
        );
        assert_eq!(
            planned(""),
            (".claude/worktrees/<name>/".into(), "worktree-<name>".into())
        );
    }

    #[test]
    fn existing_folders_are_refused_by_name() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join(".claude/worktrees/taken")).unwrap();
        let err = check_name(tmp.path(), "taken").unwrap_err().to_string();
        assert!(
            err.starts_with("worktree \"taken\" already exists at "),
            "{err}"
        );
        assert_eq!(
            check_name(tmp.path(), "free").unwrap(),
            tmp.path().join(".claude/worktrees/free")
        );
        assert!(check_name(tmp.path(), "Bad").is_err());
    }

    #[test]
    fn remote_bases_are_split_by_the_listed_remotes() {
        let remotes = "origin\nup\nup/stream\n";
        let split = |base| remote_branch(remotes, base);
        assert_eq!(split("origin/main"), Some(("origin", "main")));
        assert_eq!(split("origin/feature/x"), Some(("origin", "feature/x")));
        assert_eq!(split("up/stream/main"), Some(("up/stream", "main")));
        assert_eq!(split("up/main"), Some(("up", "main")));
        assert_eq!(split("origin/-x"), Some(("origin", "-x")));
        for local in [
            "main",
            "feature/x",
            "origin",
            "origin/",
            "originx/main",
            "other/main",
        ] {
            assert_eq!(split(local), None, "{local}");
        }
        // A refspec with a destination would write a local branch.
        assert_eq!(split("origin/main:refs/heads/x"), None);
        assert_eq!(remote_branch("", "origin/main"), None);
    }

    #[test]
    fn the_quiet_variables_reach_windows_helpers() {
        let quiet = "GIT_TERMINAL_PROMPT:GCM_INTERACTIVE";
        assert_eq!(wslenv(None), quiet);
        assert_eq!(wslenv(Some("".into())), quiet);
        assert_eq!(
            wslenv(Some("WT_SESSION/u".into())),
            *format!("WT_SESSION/u:{quiet}")
        );
    }

    /// A filesystem without clones: every file takes the plain copy.
    #[cfg(unix)]
    struct NoClones;

    #[cfg(unix)]
    impl cow::Copier for NoClones {
        fn clone_file(&self, _src: &std::fs::File, _dst: &Path) -> io::Result<()> {
            Err(io::ErrorKind::Unsupported.into())
        }

        fn copy_file(&self, src: &mut std::fs::File, dst: &Path) -> io::Result<()> {
            cow::System.copy_file(src, dst)
        }
    }

    /// Every file under `dir` with its bytes, and every symlink, relative to `dir`.
    #[cfg(unix)]
    fn tree(dir: &Path, rel: &Path, out: &mut Vec<(PathBuf, Option<Vec<u8>>)>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir.join(rel))
            .unwrap()
            .map(|e| e.unwrap())
            .collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let rel = rel.join(entry.file_name());
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                tree(dir, &rel, out);
            } else {
                let bytes = kind
                    .is_file()
                    .then(|| std::fs::read(dir.join(&rel)).unwrap());
                out.push((rel, bytes));
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_same_files_are_copied_with_or_without_clones() {
        let root = tempfile::tempdir().unwrap();
        let write = |rel: &str, text: &str| {
            let path = root.path().join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write(".env", "SECRET=1");
        write("node_modules/a/index.js", "module.exports = 1;");
        write("node_modules/a/package.json", "{}");
        write("tracked", "the main worktree's");
        std::os::unix::fs::symlink("a", root.path().join("node_modules/link")).unwrap();
        let included = b".env\0node_modules/a/index.js\0node_modules/a/package.json\0\
            node_modules/link\0node_modules\0tracked\0missing";
        let mut trees = Vec::new();
        for (name, copier) in [("w1", &cow::System as &dyn cow::Copier), ("w2", &NoClones)] {
            let worktree = worktrees_dir(root.path()).join(name);
            std::fs::create_dir_all(&worktree).unwrap();
            std::fs::write(worktree.join("tracked"), "the branch's").unwrap();
            let copied = copy_included(copier, root.path(), &worktree, included).unwrap();
            assert_eq!(copied, 3);
            let mut files = Vec::new();
            tree(&worktree, Path::new(""), &mut files);
            trees.push(files);
        }
        let some = |text: &str| Some(text.as_bytes().to_vec());
        let expected = vec![
            (PathBuf::from(".env"), some("SECRET=1")),
            (
                "node_modules/a/index.js".into(),
                some("module.exports = 1;"),
            ),
            ("node_modules/a/package.json".into(), some("{}")),
            ("tracked".into(), some("the branch's")),
        ];
        assert_eq!(trees, [expected.clone(), expected]);
    }

    /// A folder that git listed but that is a link by the time of the copy (swapped in
    /// meanwhile) is never read through: the copy fails instead of leaving the project.
    #[cfg(unix)]
    #[test]
    fn a_source_folder_swapped_for_a_link_fails_the_copy() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret"), "outside").unwrap();
        std::os::unix::fs::symlink(outside.path(), root.path().join("cache")).unwrap();
        let worktree = worktrees_dir(root.path()).join("w");
        std::fs::create_dir_all(&worktree).unwrap();
        let err = copy_included(&cow::System, root.path(), &worktree, b"cache/secret").unwrap_err();
        // `O_NOFOLLOW | O_DIRECTORY` on a link: ENOTDIR on macOS, ELOOP on Linux. The error
        // names the file (R32.2.19).
        let refused = [nix::libc::ENOTDIR, nix::libc::ELOOP].map(|code| {
            let source = canonical(root.path()).unwrap().join("cache/secret");
            format!(
                "{}: {}",
                source.display(),
                io::Error::from_raw_os_error(code)
            )
        });
        assert!(refused.contains(&err.to_string()), "{err}");
        assert!(!worktree.join("cache").exists());
    }

    /// Every entry of `dir`, which must exist.
    #[cfg(unix)]
    fn entries(dir: &Path) -> Vec<std::ffi::OsString> {
        let list = std::fs::read_dir(dir).unwrap();
        list.map(|e| e.unwrap().file_name()).collect()
    }

    /// A worktree that is not inside the repository, directly or through a link on the way,
    /// gets none of its `.worktreeinclude` files (32.12).
    #[cfg(unix)]
    #[test]
    fn files_are_copied_only_into_a_worktree_inside_the_root() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, outside) = (tmp.path().join("repo"), tmp.path().join("outside"));
        std::fs::create_dir_all(root.join(".claude")).unwrap();
        std::fs::write(root.join(".env"), "SECRET=1").unwrap();
        std::fs::create_dir_all(outside.join("w")).unwrap();
        std::os::unix::fs::symlink(&outside, worktrees_dir(&root)).unwrap();
        for worktree in [outside.join("w"), worktrees_dir(&root).join("w")] {
            let err = copy_included(&cow::System, &root, &worktree, b".env").unwrap_err();
            let real = canonical(&outside.join("w")).unwrap();
            let said = format!(
                "refusing to copy the files listed in .worktreeinclude to {}: not inside {}",
                real.display(),
                canonical(&root).unwrap().display()
            );
            assert_eq!(err.to_string(), said);
            assert!(entries(&outside.join("w")).is_empty());
        }
    }

    /// Makes `link` (relative to `root`) a symlink to `target` (relative to the link's folder,
    /// or absolute), its folders created.
    #[cfg(unix)]
    fn link(root: &Path, link: &str, target: &Path) {
        let link = root.join(link);
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(target, link).unwrap();
    }

    /// The refusal of a worktrees folder that is not a real folder of `root`, `part` being the
    /// first part that is not (`.claude` or `.claude/worktrees`).
    #[cfg(unix)]
    fn refusal(root: &Path, part: &str) -> String {
        format!(
            "{} is a link or not a folder: worktrees stay inside the repository; remove it or make it a folder",
            root.join(part).display()
        )
    }

    /// `.claude` or `.claude/worktrees` as a link (absolute or relative, even dangling) or a
    /// file: git would put the worktree wherever it leads (32.12).
    #[cfg(unix)]
    #[test]
    fn a_worktrees_folder_that_is_not_a_real_folder_is_refused() {
        let wts = ".claude/worktrees";
        // `None`: the outside folder's absolute path.
        let cases = [
            (wts, None),
            (wts, Some("../../outside")),
            (".claude", None),
            (".claude", Some("../outside")),
            (wts, Some("../../missing")),
        ];
        for (part, target) in cases {
            let tmp = tempfile::tempdir().unwrap();
            let (root, outside) = (tmp.path().join("repo"), tmp.path().join("outside"));
            std::fs::create_dir(&outside).unwrap();
            link(&root, part, &target.map_or(outside.clone(), PathBuf::from));
            let said = refusal(&root, part);
            let err = check_worktrees_dir(&root).unwrap_err();
            assert_eq!(err.to_string(), said, "{part}");
            assert_eq!(check_name(&root, "x").unwrap_err().to_string(), said);
            // The name's own rule is checked first.
            assert!(
                check_name(&root, "X")
                    .unwrap_err()
                    .to_string()
                    .starts_with("invalid")
            );
            assert!(entries(&outside).is_empty());
        }
        // A file is not a folder either.
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join(".claude"), "").unwrap();
        let err = check_worktrees_dir(tmp.path()).unwrap_err();
        assert_eq!(err.to_string(), refusal(tmp.path(), ".claude"));
    }

    #[cfg(unix)]
    #[test]
    fn real_or_missing_worktrees_folders_are_accepted() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("repo");
        std::fs::create_dir(&root).unwrap();
        // Nothing yet: git makes the folders.
        assert!(check_worktrees_dir(&root).is_ok());
        std::fs::create_dir(root.join(".claude")).unwrap();
        assert!(check_worktrees_dir(&root).is_ok());
        std::fs::create_dir(worktrees_dir(&root)).unwrap();
        assert!(check_worktrees_dir(&root).is_ok());
        assert_eq!(
            check_name(&root, "x").unwrap(),
            worktrees_dir(&root).join("x")
        );
        // A link above the root (macOS's `/var`) is the root's own path, not the repository's.
        let above = tmp.path().join("above");
        std::os::unix::fs::symlink(&root, &above).unwrap();
        assert!(check_worktrees_dir(&above).is_ok());
    }

    /// A folder that cannot be looked at is an error naming it, never taken as missing.
    #[cfg(unix)]
    #[test]
    fn an_unreadable_root_is_an_error() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("repo");
        std::fs::create_dir(&root).unwrap();
        let mode = |mode| std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(&root, mode(0o000)).unwrap();
        let err = check_worktrees_dir(&root).map_err(|e| (e.kind(), e.to_string()));
        std::fs::set_permissions(&root, mode(0o755)).unwrap();
        let denied = io::Error::from_raw_os_error(nix::libc::EACCES);
        let said = format!("{}: {denied}", root.join(".claude").display());
        assert_eq!(err, Err((io::ErrorKind::PermissionDenied, said)));
    }

    /// A worktree is never moved into a worktrees folder that leads elsewhere (32.12).
    #[cfg(unix)]
    #[test]
    fn a_rename_into_a_linked_worktrees_folder_is_refused() {
        use crate::health::tests::{commit, run};
        let tmp = tempfile::tempdir().unwrap();
        let root = canonical(tmp.path()).unwrap().join("repo");
        let outside = root.with_file_name("outside");
        std::fs::create_dir(&root).unwrap();
        run(&root, &["init", "-q", "-b", "main"]);
        commit(&root, "a");
        let made = create(&root, "a", None).unwrap();
        // The folder moved out and linked back: the worktree is still listed in it.
        std::fs::rename(worktrees_dir(&root), &outside).unwrap();
        std::os::unix::fs::symlink(&outside, worktrees_dir(&root)).unwrap();
        let err = rename(&root, &made.path, "b").unwrap_err();
        assert_eq!(err.to_string(), refusal(&root, WORKTREES_DIR));
        assert_eq!(entries(&outside), ["a"]);
        assert!(has_branch(&root, "worktree-a"));
    }

    /// A repository at `<tmp>/repo` (canonical) with one commit on `main`.
    #[cfg(unix)]
    fn repo(tmp: &Path) -> PathBuf {
        use crate::health::tests::{commit, run};
        let root = canonical(tmp).unwrap().join("repo");
        std::fs::create_dir(&root).unwrap();
        run(&root, &["init", "-q", "-b", "main"]);
        commit(&root, "a");
        root
    }

    /// Git would take it for an option, whoever asks (38.13: an archive's record).
    #[cfg(unix)]
    #[test]
    fn a_branch_like_an_option_never_reaches_git() {
        let tmp = tempfile::tempdir().unwrap();
        let root = repo(tmp.path());
        let path = root.join("w");
        let new = Head::New {
            branch: "--force",
            start: None,
        };
        for (head, named) in [(new, "--force"), (Head::Existing("-f"), "-f")] {
            let refused = add_at(&root, &path, head, CHECKOUT_TIME, None).unwrap_err();
            assert_eq!(refused.to_string(), format!("invalid branch {named:?}"));
            assert!(!path.exists());
        }
    }

    /// `git worktree add` past its time (R32.2.2), stopped in its checkout by a hung smudge
    /// filter: an error within the limit, git and its filter killed, and what git had made
    /// (the worktree, locked as "initializing", and its branch) undone.
    #[cfg(unix)]
    #[test]
    fn a_hung_checkout_is_undone_within_its_limit() {
        use crate::health::tests::run;
        let tmp = tempfile::tempdir().unwrap();
        let root = repo(tmp.path());
        let pid = tmp.path().join("pid");
        hang_checkout(&root, &format!("echo $$ > '{}'", pid.display()));
        let head = Head::New {
            branch: "worktree-a",
            start: None,
        };
        let started = std::time::Instant::now();
        let err = create_within(&root, "a", head, Duration::from_secs(2)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut, "{err}");
        let err = err.to_string();
        assert!(err.starts_with("git worktree add "), "{err}");
        let undone = "(a hook or a filter of the repository may hang); what it had made was undone";
        assert!(err.ends_with(undone), "{err}");
        assert!(started.elapsed() < Duration::from_secs(15), "not killed");
        let pid = std::fs::read_to_string(&pid).unwrap();
        assert!(
            git::fake::ended(pid.trim().parse().unwrap()),
            "left running"
        );
        assert_eq!(list(&root).unwrap().len(), 1);
        assert!(!worktrees_dir(&root).join("a").exists());
        assert!(!has_branch(&root, "worktree-a"));
        // Without the filter, the same worktree is made.
        run(&root, &["config", "--unset", "filter.hang.smudge"]);
        let made = create(&root, "a", None).unwrap();
        assert_eq!(made.path, worktrees_dir(&root).join("a"));
    }

    /// Makes the checkout of the file `slow`, committed in `root`, run `first` then hang (30 s),
    /// through a smudge filter.
    #[cfg(unix)]
    fn hang_checkout(root: &Path, first: &str) {
        use crate::health::tests::{commit, run};
        commit(root, "slow");
        std::fs::write(root.join(".gitattributes"), "slow filter=hang\n").unwrap();
        run(root, &["add", ".gitattributes"]);
        run(root, &["commit", "-q", "-m", "attributes"]);
        let smudge = format!("{first}; sleep 30");
        run(root, &["config", "filter.hang.smudge", &smudge]);
    }

    /// R32.5 LOW-3: the branch a stopped `worktree add` made is deleted only while it is still
    /// on the commit it was made on: moved meanwhile, it is kept, and the error says so.
    #[cfg(unix)]
    #[test]
    fn a_stopped_create_keeps_its_branch_once_moved() {
        let tmp = tempfile::tempdir().unwrap();
        let root = repo(tmp.path());
        let first = commit_of(&root, "HEAD").unwrap();
        // Moved by the filter, outside the checkout's own repository settings.
        let moved = format!(
            "env -u GIT_DIR -u GIT_WORK_TREE -u GIT_INDEX_FILE -u GIT_COMMON_DIR \
             git -C '{}' update-ref refs/heads/worktree-a {first}",
            root.display()
        );
        hang_checkout(&root, &moved);
        let head = Head::New {
            branch: "worktree-a",
            start: None,
        };
        let err = create_within(&root, "a", head, Duration::from_secs(2)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut, "{err}");
        let path = worktrees_dir(&root).join("a");
        let kept = format!(
            "could not all be undone: see {} and the branch worktree-a",
            path.display()
        );
        assert!(err.to_string().ends_with(&kept), "{err}");
        assert_eq!(commit_of(&root, "worktree-a"), Some(first));
        // The worktree, still on it, removed all the same.
        assert_eq!(list(&root).unwrap().len(), 1);
        assert!(!path.exists());
    }

    /// An undo removes only a worktree git lists at its path on its branch, and deletes the
    /// branch only while it is on the commit it was made on.
    #[cfg(unix)]
    #[test]
    fn an_undo_touches_only_what_the_create_made() {
        use crate::health::tests::{commit, run};
        let tmp = tempfile::tempdir().unwrap();
        let root = repo(tmp.path());
        let first = commit_of(&root, "HEAD").unwrap();
        let path = worktrees_dir(&root).join("a");
        run(&root, &["branch", "other"]);
        run(
            &root,
            &["worktree", "add", "-q", path.to_str().unwrap(), "other"],
        );
        let time = Duration::from_secs(30);
        // On another branch than the create's: not its, kept, and so not all undone.
        assert!(!undo(&root, &path, Some("worktree-a"), None, time));
        assert!(path.exists());
        assert_eq!(list(&root).unwrap().len(), 2);
        // Its own, and its branch.
        assert!(undo(&root, &path, Some("other"), Some(&first), time));
        assert!(!path.exists());
        assert!(!has_branch(&root, "other"));
        // A branch moved since is kept.
        run(&root, &["branch", "moved"]);
        commit(&root, "b");
        run(&root, &["branch", "-f", "moved", "HEAD"]);
        assert!(!undo(&root, &path, Some("moved"), Some(&first), time));
        assert!(has_branch(&root, "moved"));
        // A branch `-b` had not made yet: nothing to delete, all undone.
        assert!(undo(&root, &path, Some("never-made"), Some(&first), time));
    }

    /// A folder git leaves at the worktree's path without listing it on its branch (stopped
    /// before the worktree's `HEAD` named it) is left: the undo says it is not all undone.
    #[cfg(unix)]
    #[test]
    fn an_undo_that_leaves_the_folder_is_not_all_undone() {
        let tmp = tempfile::tempdir().unwrap();
        let root = repo(tmp.path());
        let path = worktrees_dir(&root).join("a");
        std::fs::create_dir_all(&path).unwrap();
        assert!(!undo(
            &root,
            &path,
            Some("worktree-a"),
            None,
            Duration::from_secs(30)
        ));
        assert!(path.exists());
    }

    /// A `worktree add` stopped before `-b` made its branch: nothing to delete, and the error
    /// says what it had made was undone.
    #[cfg(unix)]
    #[test]
    fn a_create_stopped_before_its_branch_was_made_is_undone() {
        use crate::git::fake::{self, Act};
        let tmp = tempfile::tempdir().unwrap();
        let root = repo(tmp.path());
        let hung = fake::on("add", Act::Hang);
        let head = Head::New {
            branch: "worktree-z",
            start: None,
        };
        let err = create_within(&root, "z", head, Duration::from_secs(1)).unwrap_err();
        drop(hung);
        assert_eq!(err.kind(), io::ErrorKind::TimedOut, "{err}");
        assert!(
            err.to_string().ends_with("what it had made was undone"),
            "{err}"
        );
        assert!(!has_branch(&root, "worktree-z"));
    }

    /// A stopped `worktree add` never deletes a branch it did not make: one `-b` names that is
    /// already there is the user's.
    #[cfg(unix)]
    #[test]
    fn a_stopped_create_keeps_a_branch_it_did_not_make() {
        use crate::git::fake::{self, Act};
        use crate::health::tests::run;
        let tmp = tempfile::tempdir().unwrap();
        let root = repo(tmp.path());
        run(&root, &["branch", "kept"]);
        let hung = fake::on("add", Act::Hang);
        let head = Head::New {
            branch: "kept",
            start: None,
        };
        let err = create_within(&root, "b", head, Duration::from_secs(1)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut, "{err}");
        assert!(fake::ended(hung.hung()), "left running");
        drop(hung);
        assert!(has_branch(&root, "kept"));
        // A process left holding git's output holds nothing: the worktree is made in time.
        let held = fake::on("add", Act::Hold);
        let started = std::time::Instant::now();
        let head = Head::New {
            branch: "worktree-c",
            start: None,
        };
        let made = create_within(&root, "c", head, Duration::from_secs(30)).unwrap();
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "waited for the holder"
        );
        assert_eq!(made.path, worktrees_dir(&root).join("c"));
        drop(held);
    }

    /// A `worktree add` git refuses in time is git's error, and nothing is undone: the
    /// branch `-b` names, already there, is kept.
    #[cfg(unix)]
    #[test]
    fn a_refused_create_is_gits_error_and_keeps_the_branch() {
        use crate::health::tests::run;
        let tmp = tempfile::tempdir().unwrap();
        let root = repo(tmp.path());
        run(&root, &["branch", "worktree-a"]);
        let err = create(&root, "a", None).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Other, "{err}");
        assert!(
            err.to_string().contains("'worktree-a' already exists"),
            "{err}"
        );
        assert!(has_branch(&root, "worktree-a"));
        assert!(!worktrees_dir(&root).join("a").exists());
    }

    /// R32.2.19: "not a branch name" only when git said so; a git that did not answer in
    /// time says that instead.
    #[cfg(unix)]
    #[test]
    fn a_branch_name_is_refused_only_by_git() {
        use crate::git::fake::{self, Act};
        let tmp = tempfile::tempdir().unwrap();
        let root = repo(tmp.path());
        let refused = check_branch(&root, "a..b").unwrap_err();
        assert_eq!(refused, r#""a..b" is not a branch name git accepts"#);
        assert_eq!(check_branch(&root, "ok"), Ok(()));
        let hung = fake::on("check-ref-format", Act::Hang);
        let err = check_branch(&root, "ok").unwrap_err();
        assert_eq!(
            err,
            format!(
                "git check-ref-format --branch ok took longer than {} s",
                git::TIME_LIMIT.as_secs_f32()
            )
        );
        drop(hung);
    }

    /// R32.2.19: an OS error names its path, and keeps its kind.
    #[cfg(unix)]
    #[test]
    fn a_missing_worktree_path_is_named() {
        let tmp = tempfile::tempdir().unwrap();
        let missing = tmp.path().join("missing");
        let payload = serde_json::json!({ "worktree_path": missing });
        let err = hook_remove(payload.as_object().unwrap()).unwrap_err();
        let gone = io::Error::from_raw_os_error(nix::libc::ENOENT);
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert_eq!(err.to_string(), format!("{}: {gone}", missing.display()));
    }

    #[test]
    fn copied_files_are_counted() {
        assert_eq!(copied_note(1), "copied 1 file listed in .worktreeinclude");
        assert_eq!(copied_note(3), "copied 3 files listed in .worktreeinclude");
    }
}

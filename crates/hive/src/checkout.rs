//! Worktrees from GitHub (17.24): a pull request checked out into a new worktree on its
//! branch, and a new worktree for an issue on a branch named from its number and title. Hive
//! only prepares the worktree; the human starts `claude`.
//!
//! What GitHub says (titles, branch names, commits) is untrusted: titles are made into
//! lowercase ASCII words and capped, a pull request's branch is checked with
//! `git check-ref-format --branch`, a commit must be hexadecimal, and each goes to git as a
//! separate argument. Nothing is fetched from a fork: its pull request comes from the base
//! repository's `refs/pull/<number>/head`, so no URL from GitHub ever reaches git. A local
//! branch that already exists is checked out as it is, never moved.
//!
//! GitHub is asked and the branch fetched before the request's [`Turn`] (R32.2.5): neither
//! changes a worktree (a fetch only moves a remote-tracking ref), and whether the branch
//! exists is read in the turn, right before the worktree is made.

use std::path::Path;

use hive_protocol::{Control, Project};
use serde_json::Value;

use crate::gh::Gh;
use crate::github::{self, ACTION_OUTPUT, Located, Turn};
use crate::projects::Projects;
use crate::worktree::{self, Head};

/// Longest branch Hive names from an issue's title or a fork's branch.
const NAME_LIMIT: usize = 64;
/// The fields of `gh pr view --json` a checkout reads.
const PULL_FIELDS: &str = "number,headRefName,headRefOid,isCrossRepository";
/// The fields of `gh issue view --json` read.
const ISSUE_FIELDS: &str = "number,title";

/// A pull request's head, as `gh pr view` gives it.
#[derive(Debug, PartialEq, Eq)]
struct PullHead {
    branch: String,
    commit: String,
    /// From another repository (a fork); unknown counts as one.
    fork: bool,
}

/// Checks pull request `number` of the repository `at` hand out into a new worktree
/// `pr-<number>`, made in `turn`. A branch of the repository itself is fetched into its
/// remote-tracking branch and the worktree gets a local branch of the same name tracking it;
/// a fork's is fetched from `refs/pull/<number>/head` onto a new branch
/// `pr-<number>-<its branch>`.
pub(crate) fn pull(
    projects: &Projects,
    turn: &Turn,
    at: &Located,
    number: u64,
) -> Result<Control, String> {
    let root = at.root();
    let (n, repo_arg) = (number.to_string(), at.repo.arg());
    let args = ["pr", "view", &n, "--repo", &repo_arg, "--json", PULL_FIELDS];
    let head = parse_pull(&at.run(&args, ACTION_OUTPUT)?, number)?;
    let remote = &at.remote;
    let (branch, refspec, start) = match head.fork {
        true => {
            github::check_head(&head.commit)?;
            let branch = named("pr", number, &head.branch);
            (branch, format!("refs/pull/{number}/head"), head.commit)
        }
        false => {
            let branch = head.branch;
            let tracking = format!("refs/remotes/{remote}/{branch}");
            (
                branch.clone(),
                format!("+refs/heads/{branch}:{tracking}"),
                tracking,
            )
        }
    };
    worktree::check_branch(root, &branch)?;
    worktree::fetch(root, remote, &refspec, &at.gh.remote_env()).map_err(shown)?;
    let name = format!("pr-{number}");
    let made = (name.as_str(), branch.as_str(), Some(start.as_str()));
    created(projects, turn, &at.project, made, None)
}

/// A new worktree for issue `number` of the followed project `id`'s repository, on the
/// branch `<number>-<title>` from `base` (fetched first when remote, as `create_worktree`),
/// made in `turn`.
pub(crate) fn issue(
    gh: &Gh,
    projects: &Projects,
    turn: &Turn,
    id: &str,
    (number, base): (u64, Option<&str>),
) -> Result<Control, String> {
    let at = github::located(gh, projects, id)?;
    let root = at.root();
    let (n, repo_arg) = (number.to_string(), at.repo.arg());
    let args = [
        "issue",
        "view",
        &n,
        "--repo",
        &repo_arg,
        "--json",
        ISSUE_FIELDS,
    ];
    let title = parse_issue(&at.run(&args, ACTION_OUTPUT)?, number)?;
    let branch = named("issue", number, &title);
    worktree::check_branch(root, &branch)?;
    let fetched = base.and_then(|base| worktree::fetch_base(root, base, &at.gh.remote_env()));
    created(
        projects,
        turn,
        &at.project,
        (&branch, &branch, base),
        fetched,
    )
}

/// The worktree `name` of `project` on `branch`, in `turn`: a new one from `start`, or the
/// local branch as it is when it already exists (said in a note, after `fetched`'s).
fn created(
    projects: &Projects,
    turn: &Turn,
    project: &Project,
    (name, branch, start): (&str, &str, Option<&str>),
    fetched: Option<String>,
) -> Result<Control, String> {
    // In turn with every other worktree change, from whether the branch exists on.
    turn.take();
    let root = Path::new(&project.path);
    let exists = worktree::has_branch(root, branch);
    let (head, kept) = match exists {
        true => {
            let note = format!("branch {branch} already existed: checked out as it is");
            (Head::Existing(branch), Some(note))
        }
        false => (Head::New { branch, start }, None),
    };
    let made = projects.create_worktree_on(&project.id, name, head);
    let (project, created) = made.map_err(|err| err.to_string())?;
    Ok(Control::WorktreeCreated {
        project,
        path: created.path.to_string_lossy().into_owned(),
        notes: fetched
            .into_iter()
            .chain(kept)
            .chain(created.notes)
            .collect(),
    })
}

/// A git error fit to show: what a remote prints is untrusted.
fn shown(err: std::io::Error) -> String {
    github::multiline(&err.to_string(), github::ERROR_LIMIT)
}

/// `gh pr view`'s answer about pull request `number`.
fn parse_pull(out: &[u8], number: u64) -> Result<PullHead, String> {
    let value = answer(out, number, "pull request")?;
    Ok(PullHead {
        branch: github::text(&value, "/headRefName").to_owned(),
        commit: github::text(&value, "/headRefOid").to_owned(),
        fork: value.pointer("/isCrossRepository").and_then(Value::as_bool) != Some(false),
    })
}

/// The title in `gh issue view`'s answer about issue `number`.
fn parse_issue(out: &[u8], number: u64) -> Result<String, String> {
    let value = answer(out, number, "issue")?;
    Ok(github::text(&value, "/title").to_owned())
}

/// `gh`'s JSON answer, when it is about `what` `number`.
fn answer(out: &[u8], number: u64, what: &str) -> Result<Value, String> {
    let value: Value =
        serde_json::from_slice(out).map_err(|err| format!("gh gave no {what}: {err}"))?;
    match github::number(&value, "/number") == number {
        true => Ok(value),
        false => Err(format!("gh gave another {what} than #{number}")),
    }
}

/// `<number>-<words>` for an issue, `pr-<number>-<words>` for a fork's pull request, from
/// `text`'s ASCII letters and digits ([`words`]), at most [`NAME_LIMIT`] long; without
/// words, `<what>-<number>`.
fn named(what: &str, number: u64, text: &str) -> String {
    let prefix = match what {
        "pr" => format!("pr-{number}"),
        _ => number.to_string(),
    };
    let words = words(text, NAME_LIMIT - prefix.len() - 1);
    match words.is_empty() {
        true => format!("{what}-{number}"),
        false => format!("{prefix}-{words}"),
    }
}

/// `text`'s runs of ASCII letters and digits, lowercase, joined by `-`, cut at `max` bytes
/// (never ending with `-`). Anything else (accents, emoji, `/`, `..`, controls) separates.
fn words(text: &str, max: usize) -> String {
    let words: Vec<String> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let mut joined = words.join("-");
    joined.truncate(max);
    joined.trim_end_matches('-').to_owned()
}

#[cfg(test)]
mod tests;

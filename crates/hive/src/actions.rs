//! The Actions view (9.32): a followed project's latest GitHub Actions workflow runs, a run's
//! jobs and steps, a failed job's log tail, and re-running or cancelling a run, through `gh`
//! as the project's space account. Built on [`crate::github`]: its repository lookup, its
//! `gh` runner, its untrusted-text helpers and its [`Lists`] (the list is fetched at most once
//! per 2 minutes for a project, branch and account unless forced).

use hive_protocol::{
    CheckState, Control, RunAction, RunDetail, RunJob, RunStep, RunSummary, Worktree,
};
use serde_json::Value;

use crate::adapter::{clip, invisible};
use crate::gh::Gh;
use crate::git::Stdout;
use crate::github::{
    ACTION_OUTPUT, Ask, LINE_LIMIT, Lists, Located, NoRepo, items, key, line, link, locate,
    located, number, text,
};
use crate::hook::now_ms;
use crate::projects::Projects;

/// Runs in a list.
const LIMIT: &str = "30";
/// The fields of `gh run list --json`; `gh run view` adds `jobs`.
const FIELDS: &str = "databaseId,number,workflowName,displayTitle,headBranch,event,status,conclusion,createdAt,startedAt,updatedAt,url";
/// Most bytes read from `gh` for the list and a run's jobs.
const LIST_OUTPUT: Stdout = Stdout::Max(1 << 20);
const VIEW_OUTPUT: Stdout = Stdout::Max(4 << 20);
/// The end of a job's log read from GitHub, however long the log is.
const RAW_LOG: Stdout = Stdout::Tail(1 << 20);
/// Most bytes of the log tail sent to the app.
const LOG_LIMIT: usize = 64 << 10;
/// Most jobs of a run (GitHub's own matrix limit) and steps of a job.
const JOBS_LIMIT: usize = 256;
const STEPS_LIMIT: usize = 100;
/// Longest status word (`startup_failure` and the like).
const WORD_LIMIT: usize = 32;

/// Answers a request of the Actions view: the messages for the app. It blocks while `gh`
/// asks GitHub.
pub fn answer(gh: &Gh, projects: &Projects, lists: &Lists, request: Control) -> Vec<Control> {
    match request {
        Control::ListRuns {
            project,
            branch,
            force,
        } => list(gh, projects, lists, (project, branch, force), None)
            .into_iter()
            .collect(),
        Control::OpenRun { project, run } => {
            let at = located(gh, projects, &project);
            vec![open(project, run, at.as_ref())]
        }
        Control::OpenJobLog { project, job } => {
            let at = located(gh, projects, &project);
            vec![job_log(project, job, at.as_ref())]
        }
        Control::ActOnRun {
            project,
            run,
            action,
            branch,
        } => act(gh, projects, lists, (project, run), action, branch),
        _ => Vec::new(),
    }
}

/// The project `id`'s `runs` on `branch` (all branches without one), as the pull requests'
/// list: from the cache while recent or rate-limited, a running fetch's, else from GitHub,
/// through the repository already `at` hand when there is one (after an action).
fn list(
    gh: &Gh,
    projects: &Projects,
    lists: &Lists,
    (id, branch, force): (String, Option<String>, bool),
    at: Option<&Located>,
) -> Option<Control> {
    let reply = |runs: Result<Vec<RunSummary>, NoRepo>, fetched_ms: u64| {
        let no_remote = matches!(runs, Err(NoRepo::NoRemote(_)));
        let (runs, error) = match runs {
            Ok(runs) => (runs, None),
            Err(why) => (Vec::new(), Some(why.into())),
        };
        Control::Runs {
            project: id.clone(),
            branch: branch.clone(),
            runs,
            fetched_ms,
            error,
            no_remote,
        }
    };
    let project = match projects.followed(&id) {
        Ok(project) => project,
        Err(err) => return Some(reply(Err(err.to_string().into()), 0)),
    };
    let env = match at {
        Some(at) => at.gh.env().clone(),
        None => projects.space_env(&id),
    };
    let key = format!("{}\n{branch:?}", key(&id, &env));
    lists.get(&key, Ask::of(force, at.is_some()), || {
        let worktrees = project.worktrees.clone();
        let fetch = |at: &Located| -> Result<_, NoRepo> {
            let repo = at.repo.arg();
            let mut args = vec!["run", "list", "--repo", &repo, "--limit", LIMIT];
            let only = branch.as_ref().map(|branch| format!("--branch={branch}"));
            args.extend(only.as_deref());
            args.extend(["--json", FIELDS]);
            let out = at.run(&args, LIST_OUTPUT)?;
            Ok(parse_list(&out, &worktrees)?)
        };
        let runs = match at {
            Some(at) => fetch(at),
            // The remote is looked up only to fetch: a cached answer runs no git (19.8).
            None => locate(gh, project, env).and_then(|at| fetch(&at)),
        };
        reply(runs, now_ms())
    })
}

/// The `run` message for run `id` of the project `project`, its repository `at`.
fn open(project: String, id: u64, at: Result<&Located, &String>) -> Control {
    let detail = at.map_err(Clone::clone).and_then(|at| {
        let (id, repo) = (id.to_string(), at.repo.arg());
        let fields = format!("{FIELDS},jobs");
        let args = ["run", "view", &id, "--repo", &repo, "--json", &fields];
        let out = at.run(&args, VIEW_OUTPUT)?;
        parse_view(&out, &at.project.worktrees)
    });
    let (detail, error) = match detail {
        Ok(detail) => (Some(detail), None),
        Err(error) => (None, Some(error)),
    };
    Control::Run {
        project,
        run: id,
        detail,
        error,
    }
}

/// The `job_log` message: the end of job `job`'s log ([`log_tail`]).
fn job_log(project: String, job: u64, at: Result<&Located, &String>) -> Control {
    let log = at.map_err(Clone::clone).and_then(|at| {
        let repo = &at.repo;
        let path = format!("repos/{}/{}/actions/jobs/{job}/logs", repo.owner, repo.name);
        let args = ["api", "--hostname", &repo.host, &path];
        let out = at.run(&args, RAW_LOG)?;
        Ok(log_tail(&String::from_utf8_lossy(&out)))
    });
    let (log, error) = match log {
        Ok(log) => (Some(log), None),
        Err(error) => (None, Some(error)),
    };
    Control::JobLog {
        project,
        job,
        log,
        error,
    }
}

/// Re-runs or cancels run `id`, then sends it and the `branch` list again.
fn act(
    gh: &Gh,
    projects: &Projects,
    lists: &Lists,
    (project, id): (String, u64),
    action: RunAction,
    branch: Option<String>,
) -> Vec<Control> {
    let failed = |message: String| {
        vec![Control::RunFailed {
            project: project.clone(),
            run: id,
            message,
        }]
    };
    let at = match located(gh, projects, &project) {
        Ok(at) => at,
        Err(message) => return failed(message),
    };
    let (run, repo) = (id.to_string(), at.repo.arg());
    let (mut args, message) = match action {
        RunAction::Rerun { failed: false } => (vec!["run", "rerun"], "Re-running every job"),
        RunAction::Rerun { failed: true } => (vec!["run", "rerun"], "Re-running the failed jobs"),
        RunAction::Cancel => (vec!["run", "cancel"], "Cancelling the run"),
    };
    args.extend([run.as_str(), "--repo", &repo]);
    if action == (RunAction::Rerun { failed: true }) {
        args.push("--failed");
    }
    if let Err(message) = at.run(&args, ACTION_OUTPUT) {
        return failed(message);
    }
    let done = Control::RunDone {
        project: project.clone(),
        run: id,
        message: message.to_owned(),
    };
    let mut replies = vec![done];
    replies.extend(again(gh, projects, lists, &at, Some(id), branch));
    replies
}

/// After a run was started, re-run or cancelled in the project `at` hand: the run `id` (when
/// known) and the `branch` list, from GitHub, within the same request.
pub(crate) fn again(
    gh: &Gh,
    projects: &Projects,
    lists: &Lists,
    at: &Located,
    id: Option<u64>,
    branch: Option<String>,
) -> Vec<Control> {
    let project = &at.project.id;
    let detail = id.map(|id| open(project.clone(), id, Ok(at)));
    let listed = list(
        gh,
        projects,
        lists,
        (project.clone(), branch, true),
        Some(at),
    );
    detail.into_iter().chain(listed).collect()
}

/// `gh run list --json`'s answer.
fn parse_list(out: &[u8], worktrees: &[Worktree]) -> Result<Vec<RunSummary>, String> {
    let list: Value =
        serde_json::from_slice(out).map_err(|err| format!("gh gave no runs: {err}"))?;
    let runs = list.as_array().ok_or("gh gave no runs")?.iter();
    Ok(runs.filter_map(|run| summary(run, worktrees)).collect())
}

/// `gh run view --json`'s answer.
fn parse_view(out: &[u8], worktrees: &[Worktree]) -> Result<RunDetail, String> {
    let view: Value =
        serde_json::from_slice(out).map_err(|err| format!("gh gave no run: {err}"))?;
    let summary = summary(&view, worktrees).ok_or("gh gave no run")?;
    let jobs = items(&view, "/jobs").iter().take(JOBS_LIMIT).map(|job| {
        let (status, state) = progress(job);
        let steps = items(job, "/steps").iter().take(STEPS_LIMIT);
        let steps = steps.map(|step| {
            let (status, state) = progress(step);
            RunStep {
                number: number(step, "/number"),
                name: line(step, "/name"),
                state,
                status,
            }
        });
        RunJob {
            id: number(job, "/databaseId"),
            name: line(job, "/name"),
            state,
            status,
            url: link(text(job, "/url")).unwrap_or_default(),
            started_at: line(job, "/startedAt"),
            completed_at: line(job, "/completedAt"),
            steps: steps.collect(),
        }
    });
    Ok(RunDetail {
        summary,
        jobs: jobs.collect(),
    })
}

/// A run of the list or of `gh run view`; none without its id.
fn summary(node: &Value, worktrees: &[Worktree]) -> Option<RunSummary> {
    let id = number(node, "/databaseId");
    (id > 0).then_some(())?;
    let branch = text(node, "/headBranch");
    let (status, state) = progress(node);
    Some(RunSummary {
        id,
        number: number(node, "/number"),
        workflow: line(node, "/workflowName"),
        title: line(node, "/displayTitle"),
        branch: clip(branch, LINE_LIMIT),
        event: word(text(node, "/event")),
        state,
        status,
        url: link(text(node, "/url")).unwrap_or_default(),
        created_at: line(node, "/createdAt"),
        started_at: line(node, "/startedAt"),
        updated_at: line(node, "/updatedAt"),
        worktree: worktrees
            .iter()
            .find(|w| w.branch.as_deref() == Some(branch))
            .map(|w| w.id.clone()),
    })
}

/// A run's, job's or step's status to show (its conclusion once completed) and its state.
fn progress(node: &Value) -> (String, CheckState) {
    let (status, conclusion) = (text(node, "/status"), text(node, "/conclusion"));
    let state = match (status, conclusion) {
        ("completed", "success") => CheckState::Passing,
        ("completed", "failure" | "timed_out" | "startup_failure") => CheckState::Failing,
        // Cancelled, skipped, neutral, stale, waiting for an approval.
        ("completed", _) => CheckState::Skipped,
        _ => CheckState::Running,
    };
    let shown = match (status, conclusion) {
        ("completed", conclusion) if !conclusion.is_empty() => conclusion,
        _ => status,
    };
    (word(shown), state)
}

/// A word of GitHub's (a status, an event): lowercase letters and `_` only, else nothing.
fn word(text: &str) -> String {
    let valid =
        text.len() <= WORD_LIMIT && text.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    match valid {
        true => text.to_owned(),
        false => String::new(),
    }
}

/// What the Actions view shows of a job's log, from its (possibly cut) end: each line without
/// GitHub's timestamp, its ANSI escapes and other control characters, and the runner's
/// grouping markers; up to the last `##[error]` line (the failed step's end, not the cleanup
/// after it) when there is one; the last [`LOG_LIMIT`] bytes of that, whole lines only.
fn log_tail(raw: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in raw.lines() {
        // GitHub starts each line with `2026-09-27T10:33:42.5489270Z `.
        let line = match line.split_at_checked(28) {
            Some((time, rest)) if time.ends_with('Z') => rest.strip_prefix(' ').unwrap_or(rest),
            _ => line,
        };
        // A carriage return redraws the line: only its last text shows.
        let line = line.rsplit('\r').next().unwrap_or_default();
        let line = strip_ansi(line);
        let hidden = ["##[endgroup]", "##[start-action ", "##[end-action "];
        if hidden.iter().any(|marker| line.starts_with(marker)) {
            continue;
        }
        let line = line.strip_prefix("##[group]").unwrap_or(&line);
        lines.push(
            line.chars()
                .filter(|&c| c == '\t' || !invisible(c))
                .collect(),
        );
    }
    if let Some(error) = lines.iter().rposition(|l| l.starts_with("##[error]")) {
        lines.truncate(error + 1);
    }
    let mut size = 0;
    let kept = lines.iter().rev().take_while(|line| {
        size += line.len() + 1;
        size <= LOG_LIMIT
    });
    let start = lines.len() - kept.count();
    lines[start..].join("\n")
}

/// `line` without its ANSI escapes: CSI (`ESC [` … final byte, colours), OSC (`ESC ]` … BEL or
/// `ESC \`, titles and links) and two-character ones.
fn strip_ansi(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        let end = match chars.next() {
            Some('[') => chars.find(|c| ('@'..='~').contains(c)),
            Some(']') => chars.find(|c| matches!(c, '\u{7}' | '\u{1b}')),
            _ => None,
        };
        // An OSC ended by `ESC \`.
        if end == Some('\u{1b}') {
            chars.next();
        }
    }
    out
}

#[cfg(test)]
mod tests;

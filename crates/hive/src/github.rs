//! GitHub through `gh` (R32.2.22): what the pull requests view (9.31), the Actions view
//! ([`crate::actions`]), running a workflow ([`crate::workflows`]) and the worktrees from GitHub
//! ([`crate::checkout`]) share, and the pull requests view itself.
//!
//! - **One request, one lookup** (R32.2.6): a request finds its project's repository and its
//!   space's `gh` once ([`located`]); its `gh` calls then share the account's token
//!   ([`SpaceGh`]), which no later request ever gets.
//! - **Untrusted output:** what `gh` prints is read with size limits, text made fit to show,
//!   links kept only when `https://`.
//! - **The lists** ([`Lists`]): fetched from GitHub at most once per [`INTERVAL`] for a project
//!   and account unless forced, less often after GitHub's rate limit; a request made while
//!   the same list is fetched gets that fetch's answer.
//! - **Worktree changes** ([`Turn`]): only a request that makes a worktree waits for the
//!   service's turn, once GitHub was asked and the branch fetched (R32.2.5).

use std::collections::HashMap;
use std::fmt;
use std::path::Path;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hive_protocol::{
    CheckState, Control, MergeMethod, Project, PullAction, PullCheck, PullDetail, PullFile,
    PullNote, PullRepo, PullState, PullSummary, ReviewDecision, ReviewState, SpaceEnv, Worktree,
};
use serde_json::Value;

use crate::adapter::{clip, invisible};
use crate::checkout;
use crate::gh::{Gh, SpaceGh};
use crate::git::{self, Stdout};
use crate::hook::now_ms;
use crate::projects::Projects;

mod threads;

/// How often the list may be fetched from GitHub without `force`.
pub const INTERVAL: Duration = Duration::from_secs(120);
/// The longest wait after GitHub's rate limit; the wait doubles from [`INTERVAL`].
const BACKOFF_LIMIT: Duration = Duration::from_secs(30 * 60);
/// The longest a list request waits for the fetch of the same list another request started
/// (its token takes up to 5 s and its `gh` call up to 30 s, `gh::TIME`): past it, it gets no
/// answer, as every such request did before R32.2.18.
const WAIT_LIMIT: Duration = Duration::from_secs(45);
/// The list's GraphQL query (one request per refresh).
const QUERY: &str = include_str!("pulls.graphql");
/// Pull requests in each list.
const FIRST: &str = "first=30";
/// The fields of `gh pr view --json` read for the details.
const VIEW_FIELDS: &str = "number,title,body,url,state,isDraft,isCrossRepository,author,headRefName,headRefOid,baseRefName,reviewDecision,reviews,comments,statusCheckRollup,files,additions,deletions,mergeable,updatedAt";
/// Most bytes read from `gh` for the list, the details and an action.
const LIST_OUTPUT: Stdout = Stdout::Max(1 << 20);
const VIEW_OUTPUT: Stdout = Stdout::Max(8 << 20);
pub(crate) const ACTION_OUTPUT: Stdout = Stdout::Max(64 << 10);
/// Most characters of a title, a name or a branch.
pub(crate) const LINE_LIMIT: usize = 256;
/// Most bytes of a description, of a review or comment, and of a URL.
const BODY_LIMIT: usize = 64 << 10;
const NOTE_LIMIT: usize = 16 << 10;
const URL_LIMIT: usize = 2048;
/// Most bytes of an error from `gh` or git.
pub(crate) const ERROR_LIMIT: usize = 4 << 10;
/// Most reviews and comments (the newest), checks and files in the details.
const NOTES_LIMIT: usize = 50;
const CHECKS_LIMIT: usize = 100;
const FILES_LIMIT: usize = 300;

/// A repository on a GitHub host.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Repo {
    pub(crate) host: String,
    pub(crate) owner: String,
    pub(crate) name: String,
}

impl Repo {
    /// `gh`'s `--repo` value.
    pub(crate) fn arg(&self) -> String {
        format!("{}/{}/{}", self.host, self.owner, self.name)
    }
}

/// Why a list has nothing from GitHub: the one lasting fact the app tells apart (36.5), or a
/// failure in its own words.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NoRepo {
    /// No remote of the repository is on this host.
    NoRemote(String),
    Failed(String),
}

impl fmt::Display for NoRepo {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NoRemote(host) => write!(f, "No remote of this repository is on {host}"),
            Self::Failed(message) => f.write_str(message),
        }
    }
}

impl From<String> for NoRepo {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

/// For the requests that only show the reason.
impl From<NoRepo> for String {
    fn from(why: NoRepo) -> Self {
        why.to_string()
    }
}

/// A followed project's GitHub repository, looked up once for one request (R32.2.6): the
/// project, its space's `gh` (which asks the account's token at most once), and the remote
/// naming the repository.
pub(crate) struct Located<'a> {
    pub(crate) project: Project,
    pub(crate) gh: SpaceGh<'a>,
    /// The name of the remote that is [`Located::repo`] ([`pick_remote`]).
    pub(crate) remote: String,
    pub(crate) repo: Repo,
}

impl Located<'_> {
    /// The project's main worktree.
    pub(crate) fn root(&self) -> &Path {
        Path::new(&self.project.path)
    }

    /// `gh <args>` in the project's main worktree ([`run`]).
    pub(crate) fn run(&self, args: &[&str], keep: Stdout) -> Result<Vec<u8>, String> {
        run(&self.gh, self.root(), args, keep)
    }
}

/// The followed project `id`, its space's `gh` and its GitHub repository.
pub(crate) fn located<'a>(
    gh: &'a Gh,
    projects: &Projects,
    id: &str,
) -> Result<Located<'a>, String> {
    let project = projects.followed(id).map_err(|err| err.to_string())?;
    Ok(locate(gh, project, projects.space_env(id))?)
}

/// `project`'s GitHub repository for its space's `env`.
pub(crate) fn locate(gh: &Gh, project: Project, env: SpaceEnv) -> Result<Located<'_>, NoRepo> {
    let (remote, repo) = remote(Path::new(&project.path), host(&env))?;
    Ok(Located {
        project,
        gh: gh.space(env),
        remote,
        repo,
    })
}

/// A request's turn with the service's worktree changes (`State::changing`, as
/// `change_worktrees` takes it), for a request that makes a worktree (R32.2.5): taken only
/// right before the worktree is made ([`Turn::take`]), once GitHub was asked and the branch
/// fetched, and kept until the new worktree is sent ([`Turn::send`]) or this is dropped, once
/// the answer is sent, so that no list of the worktrees older than that answer can follow it.
/// Merge, ready and close never take it.
pub struct Turn<'a> {
    lock: &'a tokio::sync::Mutex<()>,
    held: Mutex<Option<tokio::sync::MutexGuard<'a, ()>>>,
    /// Sends replies to the request's session at once, as its answer is sent.
    sent: &'a (dyn Fn(Vec<Control>) + Sync),
}

impl<'a> Turn<'a> {
    /// The turn on `lock`, for a request whose replies [`Turn::send`] gives to `sent`.
    pub fn new(lock: &'a tokio::sync::Mutex<()>, sent: &'a (dyn Fn(Vec<Control>) + Sync)) -> Self {
        let held = Mutex::new(None);
        Self { lock, held, sent }
    }

    /// Waits for the turn, blocking: off the async runtime (in `block_in_place` or on a thread
    /// of its own). Kept from then on. Once per request: taken again, it is already held.
    pub(crate) fn take(&self) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if held.is_none() {
            *held = Some(self.lock.blocking_lock());
        }
    }

    /// Sends `replies` now, in turn, then gives the turn back: what the request does next
    /// (the list after a checkout, up to a `gh` call and a wait for another's fetch) holds no
    /// worktree change (R32.2.5).
    pub(crate) fn send(&self, replies: Vec<Control>) {
        (self.sent)(replies);
        *self.held.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// The replies of a request answered with a [`Turn`] on `lock` by `answer`: those it sent
/// early, then those it returned.
#[cfg(test)]
#[cfg(unix)]
pub(crate) fn answered(
    lock: &tokio::sync::Mutex<()>,
    answer: impl FnOnce(&Turn) -> Vec<Control>,
) -> Vec<Control> {
    let sent = Mutex::new(Vec::new());
    let send = |replies: Vec<Control>| sent.lock().unwrap().extend(replies);
    let rest = answer(&Turn::new(lock, &send));
    let mut replies = sent.into_inner().unwrap();
    replies.extend(rest);
    replies
}

/// Answers a request of the pull requests view: the messages for the app. It blocks while
/// `gh` asks GitHub, and while a request making a worktree waits for its `turn`.
pub fn answer(
    gh: &Gh,
    projects: &Projects,
    lists: &Lists,
    turn: &Turn,
    request: Control,
) -> Vec<Control> {
    match request {
        Control::ListPulls { project, force } => list(gh, projects, lists, (project, force), None)
            .into_iter()
            .collect(),
        Control::OpenPull { project, number } => {
            let at = located(gh, projects, &project);
            let pull = open(project.clone(), number, at.as_ref());
            match at {
                // Its details show while GitHub is asked for its threads (38.10).
                Ok(at) if matches!(pull, Control::Pull { error: None, .. }) => {
                    turn.send(vec![pull]);
                    vec![threads::answer(project, number, &at)]
                }
                _ => vec![pull],
            }
        }
        Control::ActOnPull {
            project,
            number,
            action,
        } => act(gh, projects, (lists, turn), (project, number), action),
        Control::CreatePull {
            worktree,
            title,
            body,
            base,
            draft,
            push,
        } => {
            let form = Form {
                title: &title,
                body: &body,
                base: &base,
                draft,
                push,
            };
            match create(gh, projects, &worktree, form) {
                Ok((at, number)) => {
                    let project = at.project.id.clone();
                    let message = match number {
                        0 => "Opened the pull request".to_owned(),
                        _ => format!("Opened pull request #{number}"),
                    };
                    let done = Control::PullDone {
                        project: project.clone(),
                        number,
                        message,
                    };
                    let listed = list(gh, projects, lists, (project, true), Some(&at));
                    [Some(done), listed].into_iter().flatten().collect()
                }
                Err((project, message)) => vec![Control::PullFailed {
                    project,
                    number: None,
                    message,
                }],
            }
        }
        Control::CreateIssueWorktree {
            project,
            number,
            base,
        } => vec![
            checkout::issue(gh, projects, turn, &project, (number, base.as_deref()))
                .unwrap_or_else(|message| Control::CreateWorktreeFailed {
                    project,
                    name: format!("#{number}"),
                    message,
                }),
        ],
        _ => Vec::new(),
    }
}

/// The project `id`'s `pulls`: the last one while it is recent (unless `force`d) or GitHub's
/// rate limit holds, a fetch's that runs, else a new one from GitHub, through the
/// repository already `at` hand when there is one (after an action).
fn list(
    gh: &Gh,
    projects: &Projects,
    lists: &Lists,
    (id, force): (String, bool),
    at: Option<&Located>,
) -> Option<Control> {
    let failed = |why: NoRepo, fetched_ms: u64| Control::Pulls {
        project: id.clone(),
        repo: None,
        mine: Vec::new(),
        review: Vec::new(),
        fetched_ms,
        no_remote: matches!(why, NoRepo::NoRemote(_)),
        error: Some(why.into()),
    };
    // As it is now: after a checkout, with its new worktree.
    let project = match projects.followed(&id) {
        Ok(project) => project,
        Err(err) => return Some(failed(err.to_string().into(), 0)),
    };
    let env = match at {
        Some(at) => at.gh.env().clone(),
        None => projects.space_env(&id),
    };
    let key = key(&id, &env);
    lists.get(&key, Ask::of(force, at.is_some()), || {
        let worktrees = project.worktrees.clone();
        let fetched = match at {
            Some(at) => fetch(at, &worktrees).map_err(NoRepo::from),
            // The remote is looked up only to fetch: a cached answer runs no git (19.8).
            None => locate(gh, project, env).and_then(|at| Ok(fetch(&at, &worktrees)?)),
        };
        match fetched {
            Ok((repo, mine, review)) => Control::Pulls {
                project: id.clone(),
                repo: Some(repo),
                mine,
                review,
                fetched_ms: now_ms(),
                error: None,
                no_remote: false,
            },
            Err(why) => failed(why, now_ms()),
        }
    })
}

/// The list's key in the [`Cache`]: the project and the space's account.
pub(crate) fn key(id: &str, env: &SpaceEnv) -> String {
    format!("{id}\n{:?}", env.gh_account)
}

/// The repository, the account's pull requests and those asking for its review, in one
/// GraphQL request; each mapped to the project's `worktrees` on its branch.
fn fetch(
    at: &Located,
    worktrees: &[Worktree],
) -> Result<(PullRepo, Vec<PullSummary>, Vec<PullSummary>), String> {
    let Repo { host, owner, name } = &at.repo;
    let search = |filter: &str| format!("repo:{owner}/{name} is:pr {filter} sort:updated-desc");
    let fields = [
        format!("query={QUERY}"),
        format!("owner={owner}"),
        format!("name={name}"),
        format!("mine={}", search("author:@me")),
        format!("review={}", search("is:open review-requested:@me")),
    ];
    let mut args = vec!["api", "graphql", "--hostname", host, "-F", FIRST];
    for field in &fields {
        args.extend(["-f", field.as_str()]);
    }
    let out = at.run(&args, LIST_OUTPUT)?;
    parse_list(&out, worktrees)
}

/// The `pull` message for pull request `number` of the project `id`, its repository `at`.
fn open(id: String, number: u64, at: Result<&Located, &String>) -> Control {
    let pull = at.map_err(Clone::clone).and_then(|at| {
        let (number, arg) = (number.to_string(), at.repo.arg());
        let args = ["pr", "view", &number, "--repo", &arg, "--json", VIEW_FIELDS];
        let out = at.run(&args, VIEW_OUTPUT)?;
        let mut pull = parse_view(&out, &at.project.worktrees)?;
        for check in &mut pull.checks {
            check.run = check.url.as_deref().and_then(|url| run_of(url, &at.repo));
        }
        Ok(pull)
    });
    let (pull, error) = match pull {
        Ok(pull) => (Some(pull), None),
        Err(error) => (None, Some(error)),
    };
    Control::Pull {
        project: id,
        number,
        pull,
        error,
    }
}

/// Acts on pull request `number` of the project `id`, then sends it and the list again; a
/// checkout answers the new worktree instead, made and sent in its `turn`, then the list. The
/// repository is looked up once for all of it.
fn act(
    gh: &Gh,
    projects: &Projects,
    (lists, turn): (&Lists, &Turn),
    (id, number): (String, u64),
    action: PullAction,
) -> Vec<Control> {
    let failed = |message: String| Control::PullFailed {
        project: id.clone(),
        number: Some(number),
        message,
    };
    let at = match located(gh, projects, &id) {
        Ok(at) => at,
        Err(message) => return vec![failed(message)],
    };
    let (n, repo_arg) = (number.to_string(), at.repo.arg());
    let pr = |verb: &'static str| vec!["pr", verb, &n, "--repo", &repo_arg];
    let (args, message) = match &action {
        PullAction::Ready => (pr("ready"), format!("#{number} is ready for review")),
        PullAction::Close => (pr("close"), format!("Closed pull request #{number}")),
        PullAction::Merge { method, head } => {
            if let Err(message) = check_head(head) {
                return vec![failed(message)];
            }
            let mut args = pr("merge");
            args.extend([merge_flag(*method), "--match-head-commit", head]);
            (args, format!("Merged pull request #{number}"))
        }
        PullAction::Checkout => {
            let created = match checkout::pull(projects, turn, &at, number) {
                Ok(created) => created,
                Err(message) => return vec![failed(message)],
            };
            // The new worktree goes out in turn; the list after it waits for no worktree
            // change, and none for it.
            turn.send(vec![created]);
            let listed = list(gh, projects, lists, (id, true), Some(&at));
            return listed.into_iter().collect();
        }
    };
    if let Err(message) = at.run(&args, ACTION_OUTPUT) {
        return vec![failed(message)];
    }
    let done = Control::PullDone {
        project: id.clone(),
        number,
        message,
    };
    let pull = open(id.clone(), number, Ok(&at));
    let listed = list(gh, projects, lists, (id, true), Some(&at));
    [Some(done), Some(pull), listed]
        .into_iter()
        .flatten()
        .collect()
}

/// What `create_pull` asks for.
struct Form<'a> {
    title: &'a str,
    body: &'a str,
    base: &'a str,
    draft: bool,
    /// Push the branch first, to this confirmed remote and ref (27.6).
    push: Option<hive_protocol::PushAt>,
}

/// Opens a pull request from the branch of `worktree`, pushed first when asked
/// ([`crate::commit::push`]): its project's repository and the number, or the project (empty
/// when not followed) and why not.
fn create<'a>(
    gh: &'a Gh,
    projects: &Projects,
    worktree: &str,
    form: Form,
) -> Result<(Located<'a>, u64), (String, String)> {
    // Its branch as it is now, not as last listed (9.14).
    projects.forget();
    let (project, wt) = projects
        .holding(worktree)
        .map_err(|err| (String::new(), err.to_string()))?;
    let id = project.id.clone();
    let fail = |message: &str| Err((id.clone(), message.to_owned()));
    let Some(branch) = wt.branch else {
        return fail("This worktree is on no branch");
    };
    let title = form.title.trim();
    if title.is_empty() || title.chars().count() > LINE_LIMIT {
        return fail("A title of 1 to 256 characters is needed");
    }
    if form.body.len() > BODY_LIMIT {
        return fail("The description is over 64 KiB");
    }
    let base = form.base.trim();
    if base.is_empty() || base.len() > LINE_LIMIT || base.starts_with('-') {
        return fail("The base branch is not a branch name");
    }
    let env = projects.space_env(&id);
    let at = locate(gh, project, env).map_err(|err| (id.clone(), err.into()))?;
    if let Some(push) = &form.push {
        // The pull request's head is the local branch's name: its upstream ref must be that
        // very branch (`push` then checks it is still the one confirmed).
        if push.merge != format!("refs/heads/{branch}") {
            return fail("Its upstream has another name: push it in a terminal");
        }
        let env = at.gh.remote_env();
        let pushed = crate::commit::push(Path::new(&wt.path), &env, (&branch, push));
        pushed.map_err(|err| (id.clone(), format!("Could not push {branch}: {err}")))?;
    }
    let fields = [
        at.repo.arg(),
        format!("--head={branch}"),
        format!("--base={base}"),
        format!("--title={title}"),
        format!("--body={}", form.body),
    ];
    let mut args = vec!["pr", "create", "--repo"];
    args.extend(fields.iter().map(String::as_str));
    if form.draft {
        args.push("--draft");
    }
    let out = run(&at.gh, Path::new(&wt.path), &args, ACTION_OUTPUT);
    let out = out.map_err(|err| (id.clone(), err))?;
    // gh prints the new pull request's link.
    let link = String::from_utf8_lossy(&out);
    let number = link.trim().rsplit_once("/pull/").map(|(_, n)| n.parse());
    Ok((at, number.and_then(Result::ok).unwrap_or(0)))
}

/// The GitHub host of a space: its account's, else github.com.
pub(crate) fn host(env: &SpaceEnv) -> &str {
    env.gh_account
        .as_ref()
        .map_or("github.com", |space| space.account.host.as_str())
}

/// `gh <args>` in `cwd` as the space runs it. An error (`gh`'s stderr) is cut at
/// [`ERROR_LIMIT`] and names the command by its first two words: the rest can be long (the
/// query, a description).
pub(crate) fn run(
    gh: &SpaceGh,
    cwd: &Path,
    args: &[&str],
    keep: Stdout,
) -> Result<Vec<u8>, String> {
    let short: Vec<&str> = args.iter().take(2).copied().collect();
    gh.run(cwd, args, keep).map_err(|err| {
        let err = err.replacen(&args.join(" "), &short.join(" "), 1);
        multiline(&err, ERROR_LIMIT)
    })
}

/// The GitHub repository of the project at `root`, from its remotes on `host`, and that
/// remote's name. Git's own message when it cannot read the remotes (R32.2.19).
pub(crate) fn remote(root: &Path, host: &str) -> Result<(String, Repo), NoRepo> {
    let args = ["config", "--get-regexp", r"^remote\..*\.(url|gh-resolved)$"];
    // Exit 1: no remote at all.
    let out = git::output(root, &args, &[0, 1]);
    let out = out.map_err(|err| multiline(&err.to_string(), ERROR_LIMIT))?;
    if let Some(found) = pick_remote(&String::from_utf8_lossy(&out), host) {
        return Ok(found);
    }
    // `git config` also exits 1 in a folder git does not take as a repository (another user's,
    // no `HEAD`): this fails there, with the reason.
    let usable = git::output(root, &["rev-parse", "--git-dir"], &[0]);
    usable.map_err(|err| multiline(&err.to_string(), ERROR_LIMIT))?;
    Err(NoRepo::NoRemote(host.to_owned()))
}

/// The remote `gh` takes as the base repository, and that repository, from
/// `git config --get-regexp` lines: the remote `gh repo set-default` chose
/// (`gh-resolved = base`), else `upstream`, `github`, `origin`, else the first; only remotes on
/// `host`.
fn pick_remote(config: &str, host: &str) -> Option<(String, Repo)> {
    let mut base = None;
    let mut found = Vec::new();
    for (key, value) in config.lines().filter_map(|line| line.split_once(' ')) {
        let Some(key) = key.strip_prefix("remote.") else {
            continue;
        };
        if let Some(name) = key.strip_suffix(".gh-resolved") {
            base = base.or((value == "base").then_some(name));
        } else if let Some(name) = key.strip_suffix(".url")
            && let Some(repo) = parse_url(value, host)
        {
            found.push((name, repo));
        }
    }
    let rank = |name: &str| match name {
        _ if Some(name) == base => 0,
        "upstream" => 1,
        "github" => 2,
        "origin" => 3,
        _ => 4,
    };
    let best = found.into_iter().min_by_key(|(name, _)| rank(name));
    best.map(|(name, repo)| (name.to_owned(), repo))
}

/// The repository a remote URL names on `host`: `https://[user@]host/owner/name[.git]`,
/// `ssh://`, `git://`, or `[user@]host:owner/name[.git]`.
pub(crate) fn parse_url(url: &str, host: &str) -> Option<Repo> {
    let (authority, path) = match url.split_once("://") {
        Some((scheme, rest)) => {
            let known = ["https", "http", "ssh", "git", "git+ssh", "ssh+git"];
            known.contains(&scheme).then_some(())?;
            rest.split_once('/')?
        }
        None => url.split_once(':')?,
    };
    let at = authority.rsplit('@').next().unwrap_or_default();
    let at = at.split(':').next().unwrap_or_default();
    at.eq_ignore_ascii_case(host).then_some(())?;
    let path = path.trim_end_matches('/');
    let (owner, name) = path.strip_suffix(".git").unwrap_or(path).split_once('/')?;
    let valid = |part: &str| {
        let chars = |b: u8| b.is_ascii_alphanumeric() || b"-_.".contains(&b);
        !matches!(part, "" | "." | "..")
            && part.len() <= 100
            && !part.starts_with('-')
            && part.bytes().all(chars)
    };
    (valid(owner) && valid(name)).then(|| Repo {
        host: host.to_owned(),
        owner: owner.to_owned(),
        name: name.to_owned(),
    })
}

/// The string at `pointer` in `value`; empty when there is none.
pub(crate) fn text<'a>(value: &'a Value, pointer: &str) -> &'a str {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_default()
}

pub(crate) fn number(value: &Value, pointer: &str) -> u64 {
    value.pointer(pointer).and_then(Value::as_u64).unwrap_or(0)
}

pub(crate) fn items<'a>(value: &'a Value, pointer: &str) -> &'a [Value] {
    let list = value.pointer(pointer).and_then(Value::as_array);
    list.map_or(&[], Vec::as_slice)
}

/// A line of untrusted text to show ([`clip`]).
pub(crate) fn line(value: &Value, pointer: &str) -> String {
    clip(text(value, pointer), LINE_LIMIT)
}

/// Untrusted text to show (Markdown, `gh`'s errors): its lines and tabs kept, other control and invisible
/// characters dropped, cut at `max` bytes (then ending with "…").
pub(crate) fn multiline(text: &str, max: usize) -> String {
    let keep = |c: &char| matches!(c, '\n' | '\t') || !invisible(*c);
    let mut clean: String = text.chars().filter(keep).collect();
    if clean.len() > max {
        let end = (0..=max).rev().find(|&i| clean.is_char_boundary(i));
        clean.truncate(end.unwrap_or(0));
        clean.push('…');
    }
    clean
}

/// A link to open: `https://` only, without spaces or invisible characters.
pub(crate) fn link(url: &str) -> Option<String> {
    let clean = !url.chars().any(|c| c.is_whitespace() || invisible(c));
    (url.starts_with("https://") && url.len() <= URL_LIMIT && clean).then(|| url.to_owned())
}

/// The list query's answer: the repository and both lists.
fn parse_list(
    out: &[u8],
    worktrees: &[Worktree],
) -> Result<(PullRepo, Vec<PullSummary>, Vec<PullSummary>), String> {
    let answer: Value =
        serde_json::from_slice(out).map_err(|err| format!("gh gave no list: {err}"))?;
    let repo = answer
        .pointer("/data/repository")
        .filter(|repo| repo.is_object())
        .ok_or("gh gave no repository")?;
    let allowed = [
        ("/mergeCommitAllowed", MergeMethod::Merge),
        ("/squashMergeAllowed", MergeMethod::Squash),
        ("/rebaseMergeAllowed", MergeMethod::Rebase),
    ];
    let merge_methods = allowed
        .into_iter()
        .filter(|(pointer, _)| repo.pointer(pointer) == Some(&Value::Bool(true)))
        .map(|(_, method)| method)
        .collect();
    let repo = PullRepo {
        name: line(repo, "/nameWithOwner"),
        url: link(text(repo, "/url")).unwrap_or_default(),
        merge_methods,
        default_merge: match text(repo, "/viewerDefaultMergeMethod") {
            "MERGE" => Some(MergeMethod::Merge),
            "SQUASH" => Some(MergeMethod::Squash),
            "REBASE" => Some(MergeMethod::Rebase),
            _ => None,
        },
    };
    let pulls = |pointer: &str| {
        let nodes = items(&answer, pointer).iter();
        nodes.filter_map(|node| summary(node, worktrees)).collect()
    };
    Ok((repo, pulls("/data/mine/nodes"), pulls("/data/review/nodes")))
}

/// A pull request of the list query or of `gh pr view` (whose checks are counted apart).
fn summary(node: &Value, worktrees: &[Worktree]) -> Option<PullSummary> {
    let pull = number(node, "/number");
    (pull > 0).then_some(())?;
    let flag = |pointer: &str| node.pointer(pointer).and_then(Value::as_bool);
    let state = match (text(node, "/state"), flag("/isDraft")) {
        ("MERGED", _) => PullState::Merged,
        ("CLOSED", _) => PullState::Closed,
        (_, Some(true)) => PullState::Draft,
        _ => PullState::Open,
    };
    let branch = text(node, "/headRefName");
    // Only the repository's own branches are the worktrees' (a fork's `main` is not ours).
    let own = flag("/isCrossRepository") == Some(false);
    let on_branch = |w: &&Worktree| own && w.branch.as_deref() == Some(branch);
    let commit = items(node, "/commits/nodes").last();
    let rollup = commit.map(|commit| text(commit, "/commit/statusCheckRollup/state"));
    Some(PullSummary {
        number: pull,
        title: line(node, "/title"),
        url: link(text(node, "/url")).unwrap_or_default(),
        state,
        branch: clip(branch, LINE_LIMIT),
        base: line(node, "/baseRefName"),
        author: line(node, "/author/login"),
        review: match text(node, "/reviewDecision") {
            "APPROVED" => Some(ReviewDecision::Approved),
            "CHANGES_REQUESTED" => Some(ReviewDecision::ChangesRequested),
            "REVIEW_REQUIRED" => Some(ReviewDecision::ReviewRequired),
            _ => None,
        },
        checks: rollup.and_then(check_state),
        updated_at: line(node, "/updatedAt"),
        worktree: worktrees.iter().find(on_branch).map(|w| w.id.clone()),
        fork: flag("/isCrossRepository") == Some(true),
    })
}

/// A state or conclusion as GitHub names them (check runs, commit statuses and their rollup).
fn check_state(state: &str) -> Option<CheckState> {
    match state {
        "SUCCESS" => Some(CheckState::Passing),
        "FAILURE" | "ERROR" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "STARTUP_FAILURE" => {
            Some(CheckState::Failing)
        }
        "PENDING" | "EXPECTED" | "QUEUED" | "IN_PROGRESS" | "WAITING" | "REQUESTED" => {
            Some(CheckState::Running)
        }
        "NEUTRAL" | "SKIPPED" | "STALE" => Some(CheckState::Skipped),
        _ => None,
    }
}

/// `gh pr view --json`'s answer.
fn parse_view(out: &[u8], worktrees: &[Worktree]) -> Result<PullDetail, String> {
    let view: Value =
        serde_json::from_slice(out).map_err(|err| format!("gh gave no pull request: {err}"))?;
    let mut summary = summary(&view, worktrees).ok_or("gh gave no pull request")?;
    let checks: Vec<PullCheck> = items(&view, "/statusCheckRollup")
        .iter()
        .take(CHECKS_LIMIT)
        .map(check)
        .collect();
    // Like GitHub's rollup: any failing one wins, then any still running.
    let order = [
        CheckState::Failing,
        CheckState::Running,
        CheckState::Passing,
        CheckState::Skipped,
    ];
    summary.checks = order
        .into_iter()
        .find(|s| checks.iter().any(|c| c.state == *s));
    let files = items(&view, "/files").iter().take(FILES_LIMIT);
    let files = files.map(|file| PullFile {
        path: line(file, "/path"),
        additions: number(file, "/additions"),
        deletions: number(file, "/deletions"),
    });
    Ok(PullDetail {
        summary,
        body: multiline(text(&view, "/body"), BODY_LIMIT),
        head: line(&view, "/headRefOid"),
        additions: number(&view, "/additions"),
        deletions: number(&view, "/deletions"),
        conflicts: text(&view, "/mergeable") == "CONFLICTING",
        notes: notes(&view),
        checks,
        files: files.collect(),
    })
}

/// A check run (`CheckRun`) or a commit status (`StatusContext`).
fn check(item: &Value) -> PullCheck {
    let run = text(item, "/__typename") == "CheckRun";
    let (name, state, url) = match run {
        true => ("/name", "/conclusion", "/detailsUrl"),
        false => ("/context", "/state", "/targetUrl"),
    };
    let running = run && text(item, "/status") != "COMPLETED";
    let state = match running {
        true => CheckState::Running,
        false => check_state(text(item, state)).unwrap_or(CheckState::Skipped),
    };
    let workflow = line(item, "/workflowName");
    PullCheck {
        name: line(item, name),
        workflow: (!workflow.is_empty()).then_some(workflow),
        state,
        url: link(text(item, url)),
        // Set by `open`, which knows the repository.
        run: None,
    }
}

/// The run of an Actions job's page, `https://<host>/<owner>/<name>/actions/runs/<run>/job/<job>`,
/// when it is `repo`'s own: anyone may point a check at any page, even another repository's.
fn run_of(url: &str, repo: &Repo) -> Option<u64> {
    let Repo { host, owner, name } = repo;
    let runs = format!("https://{host}/{owner}/{name}/actions/runs/");
    let own = url.get(..runs.len())?.eq_ignore_ascii_case(&runs);
    own.then(|| url[runs.len()..].split('/').next()?.parse().ok())?
}

/// Reviews with a verdict or a text, and comments not hidden, oldest first; the newest
/// [`NOTES_LIMIT`].
fn notes(view: &Value) -> Vec<PullNote> {
    let reviews = items(view, "/reviews").iter().filter_map(|review| {
        let verdict = match text(review, "/state") {
            "APPROVED" => ReviewState::Approved,
            "CHANGES_REQUESTED" => ReviewState::ChangesRequested,
            "COMMENTED" => ReviewState::Commented,
            "DISMISSED" => ReviewState::Dismissed,
            _ => return None,
        };
        let empty = text(review, "/body").trim().is_empty();
        (verdict != ReviewState::Commented || !empty)
            .then(|| note(review, "/submittedAt", Some(verdict)))
    });
    let comments = items(view, "/comments").iter();
    let shown = comments.filter(|c| c.pointer("/isMinimized") != Some(&Value::Bool(true)));
    let mut notes: Vec<PullNote> = reviews
        .chain(shown.map(|c| note(c, "/createdAt", None)))
        .collect();
    notes.sort_by(|a, b| a.at.cmp(&b.at));
    notes.split_off(notes.len().saturating_sub(NOTES_LIMIT))
}

fn note(item: &Value, at: &str, review: Option<ReviewState>) -> PullNote {
    PullNote {
        author: line(item, "/author/login"),
        body: multiline(text(item, "/body"), NOTE_LIMIT),
        at: line(item, at),
        review,
    }
}

/// A head commit as the app got it: 40 (SHA-1) or 64 (SHA-256) hexadecimal digits.
pub(crate) fn check_head(head: &str) -> Result<(), String> {
    let hex = head.bytes().all(|b| b.is_ascii_hexdigit());
    match hex && matches!(head.len(), 40 | 64) {
        true => Ok(()),
        false => Err("The pull request's head is not a commit".to_owned()),
    }
}

fn merge_flag(method: MergeMethod) -> &'static str {
    match method {
        MergeMethod::Merge => "--merge",
        MergeMethod::Squash => "--squash",
        MergeMethod::Rebase => "--rebase",
    }
}

/// The lists of the GitHub views (pull requests, and 9.32's runs), shared by every session
/// (R32.2.18): their [`Cache`], and the end of a fetch, which the requests made meanwhile for
/// the same list wait for.
#[derive(Default)]
pub struct Lists {
    cache: Mutex<Cache>,
    fetched: Condvar,
    /// How many times a request began waiting for a fetch (tests wait for it).
    #[cfg(test)]
    waits: std::sync::atomic::AtomicUsize,
}

impl Lists {
    fn cache(&self) -> MutexGuard<'_, Cache> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The list for `key`, as `ask` accepts it: the last one while it is recent (unless asked
    /// anew) or GitHub's rate limit holds; else `fetch`'s answer, kept ([`Cache::done`]).
    /// While a fetch for `key` runs, it is waited for (blocking; none past [`WAIT_LIMIT`]),
    /// then its answer is taken, except after an action ([`Ask::After`]). The fetch's end is
    /// marked even when `fetch` panics, so no list stays busy.
    pub(crate) fn get(
        &self,
        key: &str,
        ask: Ask,
        fetch: impl FnOnce() -> Control,
    ) -> Option<Control> {
        self.get_within(key, ask, WAIT_LIMIT, Box::new(fetch))
    }

    /// [`Lists::get`], waiting at most `limit`. Not generic: one copy of its code, so each of
    /// its lines counts as run once any request ran it (llvm-cov counts a generic function's
    /// lines in its best single copy).
    fn get_within(
        &self,
        key: &str,
        ask: Ask,
        limit: Duration,
        fetch: Box<dyn FnOnce() -> Control + '_>,
    ) -> Option<Control> {
        let mut waited = false;
        let busy = |cache: &mut Cache| {
            let busy = cache.busy(key);
            #[cfg(test)]
            self.waits
                .fetch_add(usize::from(busy), std::sync::atomic::Ordering::SeqCst);
            waited |= busy;
            busy
        };
        let woken = self.fetched.wait_timeout_while(self.cache(), limit, busy);
        let (mut cache, timeout) = woken.unwrap_or_else(PoisonError::into_inner);
        if timeout.timed_out() {
            return None;
        }
        // A fetch that ended meanwhile answers this request too, forced or not; never one
        // that began before an action, which may list the pull request as it was.
        let force = match ask {
            Ask::Cached => false,
            Ask::Forced => !waited,
            Ask::After => true,
        };
        match cache.plan(key, force, Instant::now()) {
            Plan::Send(reply) => return Some(*reply),
            // Never `Wait`: no fetch of `key` runs, and the lock was held since.
            Plan::Fetch | Plan::Wait => {}
        }
        drop(cache);
        let _busy = Busy { lists: self, key };
        let reply = fetch();
        Some(self.cache().done(key, reply, Instant::now()))
    }
}

#[cfg(test)]
impl Lists {
    /// `ask`'s answer, asked on a thread of its own while a fetch of `key` runs; the fetch
    /// gives `reply` once `ask` waits for it (at most 10 s later).
    pub(crate) fn during_fetch<T: Send>(
        &self,
        key: &str,
        reply: Control,
        ask: impl FnOnce() -> T + Send,
    ) -> T {
        use std::sync::atomic::Ordering;
        let waits = self.waits.load(Ordering::SeqCst);
        let (began, fetching) = std::sync::mpsc::channel();
        let fetched = reply.clone();
        std::thread::scope(|scope| {
            let fetch = scope.spawn(|| {
                self.get(key, Ask::Forced, || {
                    began.send(()).unwrap();
                    // No branch of its own: every line runs whether `ask` already waits or not.
                    let _ = (0..10_000).find(|_| {
                        std::thread::sleep(Duration::from_millis(1));
                        self.waits.load(Ordering::SeqCst) > waits
                    });
                    reply
                })
            });
            fetching.recv().unwrap();
            let asked = scope.spawn(ask).join().unwrap();
            // The request that fetched gets its own answer too.
            assert_eq!(fetch.join().unwrap(), Some(fetched));
            asked
        })
    }
}

/// What a list request accepts ([`Lists::get`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ask {
    /// The last list while recent, or the answer of a fetch running.
    Cached,
    /// A new list, or the answer of a fetch running (the view's refresh).
    Forced,
    /// A list fetched after an action (a merge, a close, a checkout, a run cancelled): a fetch
    /// running, which began before it, is waited for, then the list is fetched again.
    After,
}

impl Ask {
    /// What a list asked with `force`, or `after` an action, accepts.
    pub(crate) fn of(force: bool, after: bool) -> Self {
        match (after, force) {
            (true, _) => Self::After,
            (false, true) => Self::Forced,
            (false, false) => Self::Cached,
        }
    }
}

/// A fetch of the list `key` running: its end marked when dropped ([`Cache::idle`]), and the
/// requests waiting for it woken.
struct Busy<'a> {
    lists: &'a Lists,
    key: &'a str,
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.lists.cache().idle(self.key);
        self.lists.fetched.notify_all();
    }
}

/// The last list of each project and account, and when GitHub may be asked again.
#[derive(Default)]
pub(crate) struct Cache(HashMap<String, Entry>);

#[derive(Default)]
struct Entry {
    last: Option<Control>,
    asked: Option<Instant>,
    /// A fetch runs: it answers every request made meanwhile.
    busy: bool,
    /// After GitHub's rate limit: no fetch before `retry`, and how long it waited.
    retry: Option<Instant>,
    backoff: Duration,
}

/// What a list request does.
#[derive(Debug, PartialEq)]
pub(crate) enum Plan {
    Send(Box<Control>),
    Fetch,
    Wait,
}

impl Cache {
    /// What a list request for `key` does at `now`: a fetch only when none runs, and the last
    /// list is older than [`INTERVAL`] or `force`d, and GitHub's rate limit is not holding.
    pub(crate) fn plan(&mut self, key: &str, force: bool, now: Instant) -> Plan {
        let entry = self.0.entry(key.to_owned()).or_default();
        let limited = entry.retry.is_some_and(|retry| now < retry);
        let fresh = entry.asked.is_some_and(|asked| now - asked < INTERVAL);
        match &entry.last {
            _ if entry.busy => Plan::Wait,
            Some(last) if limited || (fresh && !force) => Plan::Send(Box::new(last.clone())),
            _ => {
                entry.busy = true;
                Plan::Fetch
            }
        }
    }

    /// Whether a fetch of `key` runs.
    fn busy(&self, key: &str) -> bool {
        self.0.get(key).is_some_and(|entry| entry.busy)
    }

    /// No fetch of `key` runs any longer (it ended, or failed with no list).
    fn idle(&mut self, key: &str) {
        self.0.entry(key.to_owned()).or_default().busy = false;
    }

    /// Keeps the list (`pulls`, or 9.32's `runs`) fetched for `key` at `now`. After GitHub's
    /// rate limit (its error says so) the next fetch waits twice as long as the last one, from
    /// [`INTERVAL`] up to [`BACKOFF_LIMIT`], and the error tells when.
    pub(crate) fn done(&mut self, key: &str, mut reply: Control, now: Instant) -> Control {
        let entry = self.0.entry(key.to_owned()).or_default();
        entry.busy = false;
        entry.asked = Some(now);
        let limited = match &mut reply {
            Control::Pulls {
                error: Some(error), ..
            }
            | Control::Runs {
                error: Some(error), ..
            } if error.to_ascii_lowercase().contains("rate limit") => Some(error),
            _ => None,
        };
        entry.backoff = match limited {
            Some(_) => (entry.backoff * 2).clamp(INTERVAL, BACKOFF_LIMIT),
            None => Duration::ZERO,
        };
        entry.retry = limited.is_some().then(|| now + entry.backoff);
        if let Some(error) = limited {
            let minutes = entry.backoff.as_secs() / 60;
            *error = format!("GitHub's rate limit: Hive asks again in {minutes} min. {error}");
        }
        entry.last = Some(reply.clone());
        reply
    }
}

#[cfg(test)]
mod tests;

//! A pull request's review threads (38.10), by file and line: `gh pr view` has only its reviews
//! and general comments, so they are asked for by GraphQL, after the details. Untrusted, as all
//! that `gh` prints: at most [`PAGES`] requests, and [`SHOWN`] threads or [`BYTES`] bytes kept.

use hive_protocol::{Control, PullThread, ThreadComment, ThreadLines};
use serde_json::Value;

use super::{Located, NOTE_LIMIT, Repo, items, line, link, multiline, number, text};
use crate::git::Stdout;

const QUERY: &str = include_str!("../pull_threads.graphql");
/// Threads in a request, and the most requests for one pull request.
const PAGE: &str = "last=50";
const PAGES: usize = 4;
/// Most bytes read from `gh` for a request.
const OUTPUT: Stdout = Stdout::Max(8 << 20);
/// Most threads sent to the app, and most bytes of them.
const SHOWN: usize = 100;
const BYTES: usize = 512 << 10;
/// Longest path of a file, in bytes: longer, it is no file's.
const PATH_LIMIT: usize = 4096;
/// Longest cursor taken from GitHub for the next request, in bytes.
const CURSOR_LIMIT: usize = 256;

/// The `pull_threads` message for pull request `number` of the project `project`, its
/// repository `at`; why there are none when `gh` failed (GitHub's message, or an older GitHub's
/// that a field is unknown).
pub(super) fn answer(project: String, pull: u64, at: &Located) -> Control {
    let (threads, more, error) = match fetch(at, pull) {
        Ok((threads, more)) => (threads, more, None),
        Err(error) => (Vec::new(), 0, Some(error)),
    };
    Control::PullThreads {
        project,
        number: pull,
        threads,
        more,
        error,
    }
}

/// The threads of pull request `pull` to send, and how many more there are, asked for from the
/// newest page back. A later page that fails leaves those already here, the rest counted.
fn fetch(at: &Located, pull: u64) -> Result<(Vec<PullThread>, u64), String> {
    let Repo { host, owner, name } = &at.repo;
    let fields = [
        format!("query={QUERY}"),
        format!("owner={owner}"),
        format!("name={name}"),
    ];
    let pull = format!("number={pull}");
    let (mut threads, mut left) = (Vec::new(), 0);
    let mut before: Option<String> = None;
    for _ in 0..PAGES {
        let mut args = vec![
            "api",
            "graphql",
            "--hostname",
            host,
            "-F",
            PAGE,
            "-F",
            &pull,
        ];
        for field in fields.iter().chain(&before) {
            args.extend(["-f", field.as_str()]);
        }
        let page = match at.run(&args, OUTPUT).and_then(|out| parse(&out)) {
            Ok(page) => page,
            Err(_) if before.is_some() => break,
            Err(err) => return Err(err),
        };
        // Not held by this page nor by those after it.
        let of = if before.is_none() { page.total } else { left };
        left = of.saturating_sub(page.held);
        threads.extend(page.threads.into_iter().rev());
        before = page.before.map(|cursor| format!("before={cursor}"));
        if before.is_none() {
            break;
        }
    }
    let (threads, cut) = kept(threads);
    Ok((threads, left + cut))
}

/// A page of threads: those with a comment to show, oldest first; how many GitHub gave (`held`)
/// and has in all; and the cursor of the page before it, if any.
struct Page {
    threads: Vec<PullThread>,
    held: u64,
    total: u64,
    before: Option<String>,
}

fn parse(out: &[u8]) -> Result<Page, String> {
    let answer: Value =
        serde_json::from_slice(out).map_err(|err| format!("gh gave no review threads: {err}"))?;
    let list = answer
        .pointer("/data/repository/pullRequest/reviewThreads")
        .filter(|list| list.is_object())
        .ok_or("gh gave no review threads")?;
    let nodes = items(list, "/nodes");
    let cursor = text(list, "/pageInfo/startCursor");
    let more = list.pointer("/pageInfo/hasPreviousPage") == Some(&Value::Bool(true));
    let usable = !cursor.is_empty() && cursor.len() <= CURSOR_LIMIT;
    Ok(Page {
        threads: nodes.iter().filter_map(thread).collect(),
        held: nodes.len() as u64,
        total: number(list, "/totalCount"),
        before: (more && usable).then(|| cursor.to_owned()),
    })
}

/// A thread with its comments not hidden; none when all are, or it names no file.
fn thread(node: &Value) -> Option<PullThread> {
    let path = text(node, "/path");
    let all = items(node, "/comments/nodes");
    let shown = all
        .iter()
        .filter(|c| c.pointer("/isMinimized") != Some(&Value::Bool(true)));
    let comments: Vec<ThreadComment> = shown
        .map(|comment| ThreadComment {
            id: line(comment, "/id"),
            // GitHub's own name for an account that is gone.
            author: match line(comment, "/author/login") {
                gone if gone.is_empty() => "ghost".to_owned(),
                login => login,
            },
            body: multiline(text(comment, "/body"), NOTE_LIMIT),
            at: line(comment, "/createdAt"),
        })
        .collect();
    let named = !path.is_empty() && path.len() <= PATH_LIMIT;
    (named && !comments.is_empty()).then_some(())?;
    let flag = |pointer: &str| node.pointer(pointer) == Some(&Value::Bool(true));
    Some(PullThread {
        id: line(node, "/id"),
        path: crate::adapter::clip(path, PATH_LIMIT),
        lines: lines(node),
        resolved: flag("/isResolved"),
        outdated: flag("/isOutdated"),
        url: all.first().and_then(|first| link(text(first, "/url"))),
        more: number(node, "/comments/totalCount").saturating_sub(all.len() as u64),
        comments,
    })
}

/// The lines a thread is on, else (outdated) those it was on; none for one on the whole file,
/// which GitHub may give a line.
fn lines(node: &Value) -> Option<ThreadLines> {
    (text(node, "/subjectType") != "FILE").then_some(())?;
    let at = |end: &str, start: &str| match (number(node, end), number(node, start)) {
        (0, _) => None,
        (to, 0) => Some((to, to)),
        (to, from) => Some((from.min(to), to)),
    };
    let (from, to) =
        at("/line", "/startLine").or_else(|| at("/originalLine", "/originalStartLine"))?;
    Some(ThreadLines {
        from,
        to,
        old: text(node, "/diffSide") == "LEFT",
    })
}

/// Of `threads`, newest first, those to send, within [`SHOWN`] and [`BYTES`], and how many are
/// left out: the open ones first, then the outdated, then the resolved, each oldest first.
fn kept(mut threads: Vec<PullThread>) -> (Vec<PullThread>, u64) {
    let rank = |t: &PullThread| (t.resolved, t.outdated);
    threads.sort_by_key(rank);
    let mut bytes = 0;
    let fits = threads.iter().take(SHOWN).take_while(|t| {
        let texts = t.comments.iter().map(|c| c.author.len() + c.body.len());
        bytes += t.path.len() + texts.sum::<usize>();
        bytes <= BYTES
    });
    let fits = fits.count();
    let cut = (threads.len() - fits) as u64;
    threads.truncate(fits);
    threads.reverse();
    threads.sort_by_key(rank);
    (threads, cut)
}

#[cfg(test)]
mod tests;

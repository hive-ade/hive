//! Searching the text of a worktree's files (the sidebar's Files, "Contents"): `git grep` over
//! tracked files and untracked ones that are not ignored, as a fixed string, ignoring case.
//! Binary files are skipped.

use std::ffi::OsStr;
use std::io;
use std::path::Path;

use hive_protocol::SearchMatch;

use crate::git;

/// Longest query accepted, in bytes.
pub const QUERY_LIMIT: usize = 256;
/// Most matches sent; more make the answer `truncated`.
pub const MATCH_LIMIT: usize = 1000;
/// Most matching lines taken from one file.
const PER_FILE: &str = "--max-count=50";
/// Most characters of a matching line sent.
const TEXT_LIMIT: usize = 300;
/// Most bytes read from `git grep`: git is stopped there, and the matches whole by then are
/// the answer (`truncated`).
const OUTPUT_LIMIT: u64 = 16_777_216; // 16 MiB

/// The lines of the worktree at `dir` holding `query`, in path order, and whether there were
/// more than [`MATCH_LIMIT`] (or more than [`OUTPUT_LIMIT`] bytes of them). With `plain` (a
/// folder project, 23.1), `dir` is in no repository and is searched as the work tree of that
/// empty one ([`git::command_in`]). Git is stopped as soon as it printed one match more than
/// are kept, or `stop` says so (a newer search replaced this one: an error of kind
/// `Interrupted`), or at [`git::TIME_LIMIT`]: the matches found by then are the answer,
/// `truncated`.
pub fn search(
    dir: &Path,
    plain: Option<&Path>,
    query: &str,
    stop: &dyn Fn() -> bool,
) -> io::Result<(Vec<SearchMatch>, bool)> {
    search_within(dir, plain, query, stop, git::TIME_LIMIT)
}

/// [`search`] cut at `time`; git is killed a grace later if it did not stop by then.
fn search_within(
    dir: &Path,
    plain: Option<&Path>,
    query: &str,
    stop: &dyn Fn() -> bool,
    time: std::time::Duration,
) -> io::Result<(Vec<SearchMatch>, bool)> {
    if query.trim().is_empty() || query.len() > QUERY_LIMIT || query.contains(['\n', '\r']) {
        return Err(io::Error::other(format!(
            "search for 1 to {QUERY_LIMIT} bytes on one line"
        )));
    }
    let args = [
        "grep",
        "-n",
        "-I",
        "-i",
        "-F",
        "-z",
        "--untracked",
        "--no-color",
        "--full-name",
        PER_FILE,
        "-e",
        query,
    ]
    .map(OsStr::new);
    let tree = plain.map(|plain| {
        [
            OsStr::new("--git-dir"),
            plain.as_os_str(),
            OsStr::new("--work-tree"),
            dir.as_os_str(),
        ]
    });
    let args: Vec<&OsStr> = tree.iter().flatten().copied().chain(args).collect();
    let mut command = git::command(dir)?;
    command.args(&args);
    let keep = git::Stdout::Cut(OUTPUT_LIMIT);
    let (mut records, mut stopped) = (Records::default(), false);
    // Asked after each read and every poll: cut at `time`, before git's own limit.
    let late = std::time::Instant::now() + time;
    let mut enough = |out: &[u8]| {
        stopped = stop();
        stopped || records.past_limit(out) || std::time::Instant::now() >= late
    };
    let limit = time + git::OUTPUT_GRACE;
    let ran = git::ran_until(command, "git", &args, &[], keep, limit, &mut enough)?;
    if stopped {
        let replaced = "a newer search replaced this one";
        return Err(io::Error::new(io::ErrorKind::Interrupted, replaced));
    }
    // Exit code 1: nothing matched.
    let ran = git::checked(ran, "git", &args, &[0, 1], keep)?;
    // Cut: only its whole records.
    let whole = if ran.cut { records.end } else { ran.out.len() };
    let (matches, truncated) = parse(&ran.out[..whole]);
    Ok((matches, truncated || ran.cut))
}

/// Counts the whole records of `git grep -z`'s output as it comes, those [`parse`] keeps.
#[derive(Debug, Default, PartialEq, Eq)]
struct Records {
    /// Where the next record starts: all before it is whole records.
    end: usize,
    /// How many of them have a line number.
    count: usize,
}

impl Records {
    /// Whether `out`, all of the output so far, holds more than [`MATCH_LIMIT`] matches;
    /// counted from where the last call stopped.
    fn past_limit(&mut self, out: &[u8]) -> bool {
        // Each record takes at least one byte: bounded by the output.
        for _ in self.end..out.len() {
            if self.count > MATCH_LIMIT {
                break;
            }
            let Some((_, after)) = split_once(&out[self.end..], 0) else {
                break;
            };
            let Some((line, after)) = split_once(after, 0) else {
                break;
            };
            let Some((_, after)) = split_once(after, b'\n') else {
                break;
            };
            self.end = out.len() - after.len();
            self.count += usize::from(number(line).is_some());
        }
        self.count > MATCH_LIMIT
    }
}

/// A record's line number.
fn number(line: &[u8]) -> Option<u64> {
    std::str::from_utf8(line).ok()?.parse().ok()
}

/// Parses `git grep -n -z`: `path\0line\0text\n` per match (a path may hold any byte but NUL).
pub fn parse(out: &[u8]) -> (Vec<SearchMatch>, bool) {
    let mut matches = Vec::new();
    let mut rest = out;
    // Each record takes at least one byte: bounding the loop by the input keeps it finite
    // even if a split stopped moving forward.
    for _ in 0..out.len() {
        let Some((path, after)) = split_once(rest, 0) else {
            break;
        };
        let Some((line, after)) = split_once(after, 0) else {
            break;
        };
        let (text, after) = split_once(after, b'\n').unwrap_or((after, &[]));
        rest = after;
        let Some(line) = number(line) else {
            continue;
        };
        if matches.len() == MATCH_LIMIT {
            return (matches, true);
        }
        matches.push(SearchMatch {
            path: String::from_utf8_lossy(path).into_owned(),
            line,
            text: String::from_utf8_lossy(text)
                .chars()
                .take(TEXT_LIMIT)
                .collect(),
        });
    }
    (matches, false)
}

fn split_once(bytes: &[u8], at: u8) -> Option<(&[u8], &[u8])> {
    let i = bytes.iter().position(|&b| b == at)?;
    Some((&bytes[..i], &bytes[i + 1..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A search no newer one replaces.
    fn never() -> bool {
        false
    }

    fn found(path: &str, line: u64, text: &str) -> SearchMatch {
        SearchMatch {
            path: path.into(),
            line,
            text: text.into(),
        }
    }

    #[test]
    fn matches_are_parsed() {
        let out = b"a.txt\x001\x00Hello world\nd/b c.txt\x0012\x00x hello\nodd\npath\x003\x00last";
        assert_eq!(
            parse(out),
            (
                vec![
                    found("a.txt", 1, "Hello world"),
                    found("d/b c.txt", 12, "x hello"),
                    found("odd\npath", 3, "last"),
                ],
                false
            )
        );
        // A bad line number is skipped; a cut record ends the list.
        assert_eq!(
            parse(b"a\x00x\x00t\nb\x002\x00u\n"),
            (vec![found("b", 2, "u")], false)
        );
        assert_eq!(parse(b"a\x001"), (vec![], false));
        assert_eq!(parse(b"a"), (vec![], false));
        assert_eq!(parse(b""), (vec![], false));
    }

    #[test]
    fn long_lines_and_many_matches_are_cut() {
        let long = format!("a\x001\x00{}\n", "é".repeat(TEXT_LIMIT + 5));
        let (matches, _) = parse(long.as_bytes());
        assert_eq!(matches[0].text.chars().count(), TEXT_LIMIT);
        let many = "a\x001\x00t\n".repeat(MATCH_LIMIT);
        assert_eq!(
            parse(many.as_bytes()),
            (vec![found("a", 1, "t"); MATCH_LIMIT], false)
        );
        let more = "a\x001\x00t\n".repeat(MATCH_LIMIT + 1);
        let (matches, truncated) = parse(more.as_bytes());
        assert_eq!((matches.len(), truncated), (MATCH_LIMIT, true));
    }

    #[test]
    fn a_repository_is_searched() {
        let dir = tempfile::tempdir().unwrap();
        let init = git::command(dir.path())
            .unwrap()
            .args(["init", "-q"])
            .status()
            .unwrap();
        assert!(init.success());
        std::fs::write(dir.path().join("a.txt"), "one\nTwo two\n").unwrap();
        assert_eq!(
            search(dir.path(), None, "two", &never).unwrap(),
            (vec![found("a.txt", 2, "Two two")], false)
        );
        assert_eq!(
            search(dir.path(), None, "three", &never).unwrap(),
            (vec![], false)
        );
        // A query of exactly the limit is still searched.
        let longest = "x".repeat(QUERY_LIMIT);
        assert_eq!(
            search(dir.path(), None, &longest, &never).unwrap(),
            (vec![], false)
        );
    }

    #[test]
    fn a_folder_in_no_repository_is_searched_with_an_empty_one() {
        let tmp = tempfile::tempdir().unwrap();
        let (plain, dir) = (tmp.path().join("plain.git"), tmp.path().join("f"));
        let init = git::command(tmp.path())
            .unwrap()
            .args(["init", "-q", "--bare", "plain.git"])
            .status()
            .unwrap();
        assert!(init.success());
        std::fs::create_dir_all(dir.join("out")).unwrap();
        std::fs::write(dir.join("a.txt"), "one two\n").unwrap();
        std::fs::write(dir.join("out/b.txt"), "two\n").unwrap();
        std::fs::write(dir.join(".gitignore"), "out/\n").unwrap();
        // What `.gitignore` ignores is not searched.
        assert_eq!(
            search(&dir, Some(&plain), "two", &never).unwrap(),
            (vec![found("a.txt", 1, "one two")], false)
        );
        assert!(search(&dir, None, "two", &never).is_err());
    }

    #[test]
    fn bad_queries_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        for query in ["", "  ", "a\nb", "a\rb", &"x".repeat(QUERY_LIMIT + 1)] {
            let err = search(dir.path(), None, query, &never)
                .unwrap_err()
                .to_string();
            assert_eq!(err, "search for 1 to 256 bytes on one line", "{query:?}");
        }
        // Outside a git repository git fails, and says why.
        let err = search(dir.path(), None, "x", &never)
            .unwrap_err()
            .to_string();
        assert!(err.starts_with("git grep "), "{err}");
    }

    #[test]
    fn records_are_counted_as_they_come() {
        let mut records = Records::default();
        // Not whole yet.
        assert!(!records.past_limit(b"a"));
        assert!(!records.past_limit(b"a\x001"));
        assert!(!records.past_limit(b"a\x001\x00t"));
        assert_eq!(records, Records::default());
        let mut out = b"a\x001\x00t\n".to_vec();
        assert!(!records.past_limit(&out));
        assert_eq!(records, Records { end: 6, count: 1 });
        // A bad line number is a record, not a match; a path may hold a line break.
        out.extend_from_slice(b"b\x00x\x00u\nodd\npath\x002\x00v\n");
        assert!(!records.past_limit(&out));
        assert_eq!(
            records,
            Records {
                end: out.len(),
                count: 2
            }
        );
        // One more than are kept: enough, and counting stops there.
        let rest = "c\x003\x00w\n".repeat(MATCH_LIMIT - 2);
        out.extend_from_slice(rest.as_bytes());
        assert!(!records.past_limit(&out));
        assert_eq!(records.count, MATCH_LIMIT);
        out.extend_from_slice(b"d\x004\x00x\ne\x005\x00y\n");
        assert!(records.past_limit(&out));
        let end = out.len() - b"e\x005\x00y\n".len();
        assert_eq!(
            records,
            Records {
                end,
                count: MATCH_LIMIT + 1
            }
        );
        assert!(records.past_limit(&out));
        assert_eq!(records.end, end);
        // What it counted is what `parse` keeps.
        assert_eq!(parse(&out[..end]).0.len(), MATCH_LIMIT);
    }

    /// A worktree at `dir` with `files` (name, contents).
    fn repo(dir: &Path, files: &[(String, String)]) {
        let init = git::command(dir).unwrap().args(["init", "-q"]).status();
        assert!(init.unwrap().success());
        for (name, contents) in files {
            std::fs::write(dir.join(name), contents).unwrap();
        }
    }

    #[test]
    fn a_search_past_the_limits_gives_its_first_matches() {
        // More matches than are kept: the first ones.
        let dir = tempfile::tempdir().unwrap();
        let line = "x needle\n".repeat(50);
        let files: Vec<_> = (0..30)
            .map(|i| (format!("f{i:02}.txt"), line.clone()))
            .collect();
        repo(dir.path(), &files);
        let (matches, truncated) = search(dir.path(), None, "needle", &never).unwrap();
        assert_eq!((matches.len(), truncated), (MATCH_LIMIT, true));
        assert_eq!(matches[0], found("f00.txt", 1, "x needle"));
        assert_eq!(matches[MATCH_LIMIT - 1], found("f19.txt", 50, "x needle"));
        // More than `OUTPUT_LIMIT` bytes of them (an error before): git is stopped, and the
        // matches whole by then are the answer.
        let dir = tempfile::tempdir().unwrap();
        let long = format!("needle {}\n", "y".repeat(1 << 20)).repeat(18);
        repo(dir.path(), &[("long.txt".into(), long)]);
        let (matches, truncated) = search(dir.path(), None, "needle", &never).unwrap();
        assert_eq!((matches.len(), truncated), (15, true));
        let text = format!("needle {}", "y".repeat(TEXT_LIMIT - 7));
        assert_eq!(matches[14], found("long.txt", 15, &text));
    }

    /// The search's git stopped at its time (R32.2.2), its matches by then the answer, or by a
    /// newer search (R32.2.7), an error.
    #[cfg(unix)]
    #[test]
    fn a_hung_or_replaced_search_stops_its_git() {
        use crate::git::fake::{self, Act};
        let dir = tempfile::tempdir().unwrap();
        repo(dir.path(), &[("a.txt".into(), "needle\n".into())]);
        let hung = fake::on("grep", Act::Hang);
        let (started, time) = (std::time::Instant::now(), std::time::Duration::from_secs(1));
        let none = search_within(dir.path(), None, "needle", &never, time).unwrap();
        assert_eq!(none, (vec![], true));
        assert!(started.elapsed() < time * 3, "not stopped");
        assert!(fake::ended(hung.hung()), "left running");
        // Replaced: stopped as soon as it is told (it is asked while git prints nothing).
        let started = std::time::Instant::now();
        let replaced = || started.elapsed() > std::time::Duration::from_millis(300);
        let err = search(dir.path(), None, "needle", &replaced).unwrap_err();
        assert_eq!(
            (err.kind(), err.to_string()),
            (
                io::ErrorKind::Interrupted,
                "a newer search replaced this one".into()
            )
        );
        assert!(started.elapsed() < git::TIME_LIMIT / 2, "not stopped");
        assert!(fake::ended(hung.pids("hung")[1]), "left running");
        drop(hung);
        // A process left holding git's output holds nothing.
        let held = fake::on("grep", Act::Hold);
        let started = std::time::Instant::now();
        let found_ = search(dir.path(), None, "needle", &never).unwrap();
        assert!(
            started.elapsed() < git::TIME_LIMIT / 2,
            "waited for the holder"
        );
        assert_eq!(found_, (vec![found("a.txt", 1, "needle")], false));
        drop(held);
        // Past its time once it printed matches: those, `truncated`.
        let stalled = fake::on("grep", Act::Stall);
        let started = std::time::Instant::now();
        let some = search_within(dir.path(), None, "needle", &never, time).unwrap();
        assert_eq!(some, (vec![found("a.txt", 1, "needle")], true));
        assert!(started.elapsed() >= time, "cut before its time");
        assert!(fake::ended(stalled.hung()), "left running");
    }
}

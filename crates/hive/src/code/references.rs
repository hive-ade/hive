//! Find all references and go to definition (30.3, spike §5.2 and §8): the file's server's
//! `textDocument/references` and `textDocument/definition`, its answer untrusted (at most
//! [`REFERENCES_LIMIT`] and [`DEFINITIONS_LIMIT`] locations, each path checked). A reference
//! is kept only inside the worktree, with its line's text; without a server, the worktree's
//! whole-word text matches (`git grep -w -F`, Q3). A definition outside the worktree is kept
//! by its resolved path, which the session may then open read-only (Q5): only a file a server
//! named to it ([`Manager::named`]).

use std::collections::{BTreeMap, VecDeque};
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use hive_protocol::{
    DEFINITIONS_LIMIT, DefinitionLocation, REFERENCES_LIMIT, ReferenceFile, ReferenceMatch,
};
use serde_json::{Map, Value, json};
use tokio::io::AsyncReadExt;

use super::occurrences::position;
use super::text::{Doc, Position};
use super::{Manager, QueryError, capped, lsp, provides};
use crate::paths::canonical;
use crate::{file, git, search};

/// The most characters of a line sent (as `hive::search`).
const LINE_LIMIT: usize = 300;
/// The most paths outside the worktrees a session's definitions named, kept for `open_file`
/// (Q5); the oldest go.
pub const NAMED: usize = 64;
/// The most bytes read from `git grep`: what was read past it is enough.
const OUTPUT_LIMIT: u64 = 16 << 20;
/// The most bytes of `git grep`'s error output kept.
const ERROR_LIMIT: u64 = 64 << 10;

/// What is asked of the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    References,
    Definition,
}

impl Kind {
    fn method(self) -> &'static str {
        match self {
            Self::References => "textDocument/references",
            Self::Definition => "textDocument/definition",
        }
    }

    fn provider(self) -> &'static str {
        match self {
            Self::References => "referencesProvider",
            Self::Definition => "definitionProvider",
        }
    }

    fn most(self) -> usize {
        match self {
            Self::References => REFERENCES_LIMIT,
            Self::Definition => DEFINITIONS_LIMIT,
        }
    }
}

/// A place a server named: a file (absolute, as it said) and a range in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub path: PathBuf,
    pub start: Position,
    pub end: Position,
}

/// What a query found.
#[derive(Debug, PartialEq, Eq)]
pub enum Located {
    /// The server's locations, and whether it gave more than the most.
    Server(Vec<Location>, bool),
    /// No server answers for the file (none, not ready, without the provider, or it failed).
    NoServer,
    /// The text moved past `seq` (before the server answered or after), or the file closed
    /// meanwhile: an answer would be about another text.
    Outdated,
}

impl Located {
    /// What a request that failed with `why` found (a cancel is no answer, and never comes here).
    fn after(why: &QueryError) -> Self {
        if *why == QueryError::Outdated {
            Self::Outdated
        } else {
            Self::NoServer
        }
    }
}

/// What a `references` says when its text moved on (30.3's review: a panel waits for it).
pub const OUTDATED: &str = "The file changed while searching; search again";

/// The most bytes of a `references` reply's files as JSON, under the frame's `MAX_PAYLOAD` with
/// room for the rest (30.3's security review: 2,000 matches of long paths and escaped control
/// characters would not fit, and a frame too large is dropped).
pub const REPLY_BUDGET: usize = 3_670_016; // 3.5 MiB

impl Manager {
    /// `find_references` or `find_definition` `id` of the session `session`: the server's
    /// locations for the symbol at the offset `at` of its open file's text at `seq`. `None` (no
    /// answer at all) when it was cancelled (before it started too).
    pub async fn locate(
        &self,
        (session, seq): (u64, u64),
        (worktree, path): (&str, &str),
        (at, id): (u32, u64),
        kind: Kind,
    ) -> Option<Located> {
        if self.cancelled_early((session, id)) {
            return None;
        }
        let place = (worktree, path);
        let at = usize::try_from(at).unwrap_or(usize::MAX);
        let found = self.with_text((session, seq), place, |doc, language| {
            (doc.position(at), language.to_owned())
        });
        let (position, language) = match found {
            Ok(Some(found)) => found,
            Ok(None) => return Some(Located::NoServer),
            Err(_) => return Some(Located::Outdated),
        };
        let caps = self.capabilities(worktree, &language);
        if !caps.is_some_and(|caps| provides(&caps, kind.provider())) {
            return Some(Located::NoServer);
        }
        let mut params = Map::from_iter([("position".to_owned(), position.json())]);
        if kind == Kind::References {
            params.insert("context".into(), json!({"includeDeclaration": true}));
        }
        let asked = self.request((session, seq), place, kind.method(), params, Some(id));
        let value = match asked.await {
            Ok(value) => value,
            Err(QueryError::Cancelled) => return None,
            // An edit landing just as it was sent: outdated; a server's failure: no server.
            Err(why) => return Some(Located::after(&why)),
        };
        // Still about the text it was asked of.
        if !matches!(
            self.with_text((session, seq), place, |_, _| ()),
            Ok(Some(()))
        ) {
            return Some(Located::Outdated);
        }
        let (locations, more) = locations(value, kind.most());
        Some(Located::Server(locations, more))
    }

    /// The paths outside the worktrees a definition named to the session `session` (Q5):
    /// `open_file` reads them for it alone. At most [`NAMED`] kept, the latest.
    pub fn name(&self, session: u64, paths: Vec<PathBuf>) {
        let mut state = self.state();
        let named = state.named.entry(session).or_default();
        for path in paths {
            named.retain(|kept| *kept != path);
            if named.len() == NAMED {
                named.pop_front();
            }
            named.push_back(path);
        }
    }

    /// Whether a definition named `path` to the session `session` (and it is still kept).
    pub fn named(&self, session: u64, path: &Path) -> bool {
        let state = self.state();
        let named = state.named.get(&session).map(VecDeque::iter);
        named.into_iter().flatten().any(|kept| kept == path)
    }

    /// The text of the open file `path` of `worktree`, as the service keeps it: what its server
    /// answers about.
    pub fn buffer(&self, worktree: &str, path: &str) -> Option<String> {
        let state = self.state();
        let doc = state.docs.get(&(worktree.to_owned(), path.to_owned()))?;
        doc.text.as_ref().map(Doc::text)
    }
}

/// A server's `Location`, `Location[]` or `LocationLink[]` (`null`: none), at most `most`, and
/// whether there were more; an item that is not one is left out.
fn locations(value: Value, most: usize) -> (Vec<Location>, bool) {
    let (items, more) = match value {
        Value::Object(_) => (vec![value], false),
        list => capped(list, most),
    };
    (items.iter().filter_map(location).collect(), more)
}

/// A `Location` (`uri`, `range`) or a `LocationLink` (`targetUri`, its
/// `targetSelectionRange`, the name, else its `targetRange`).
fn location(item: &Value) -> Option<Location> {
    let (uri, range) = match item.get("targetUri") {
        Some(uri) => {
            let selection = item.get("targetSelectionRange");
            (uri, selection.unwrap_or(&item["targetRange"]))
        }
        None => (&item["uri"], &item["range"]),
    };
    Some(Location {
        path: lsp::path(uri.as_str()?)?,
        start: position(&range["start"])?,
        end: position(&range["end"])?,
    })
}

/// `path`'s place in the canonical folder `root`, `/`-separated, when it resolves inside it
/// (links followed): `None` outside it, gone, or not UTF-8.
fn inside(root: &Path, path: &Path) -> Option<String> {
    let real = canonical(path).ok()?;
    // Resolved, its parts are names only.
    let rel = real.strip_prefix(root).ok()?;
    let parts: Vec<&str> = rel.iter().map(OsStr::to_str).collect::<Option<_>>()?;
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The text of the file `rel` of the canonical folder `root`: a regular file inside it, at
/// most 1 MiB of UTF-8 without a NUL.
fn disk_text(root: &Path, rel: &str) -> Option<String> {
    let mut file = file::open_inside(root, rel).ok()??;
    let file::Side::Bytes(bytes) = file::limited(&mut file).ok()? else {
        return None;
    };
    String::from_utf8(bytes)
        .ok()
        .filter(|text| !text.contains('\0'))
}

/// `location` as a match on its line of `lines` (`None`: its file could not be read, so it is
/// taken as the server said, with no text); `None` when its start is past the text.
fn on_line(lines: Option<&[&[u16]]>, location: &Location) -> Option<ReferenceMatch> {
    let (start, end) = (location.start, location.end);
    let Some(lines) = lines else {
        let length = if end.line == start.line {
            end.character.saturating_sub(start.character)
        } else {
            0
        };
        return Some(ReferenceMatch {
            line: start.line,
            character: start.character,
            length,
            text: String::new(),
        });
    };
    let line = *lines.get(usize::try_from(start.line).ok()?)?;
    let width = u32::try_from(line.len()).ok()?;
    if start.character > width {
        return None;
    }
    let to = if end.line == start.line {
        end.character.clamp(start.character, width)
    } else {
        width
    };
    // At most two units a character: the line's start holds its first ones.
    let head = &line[..line.len().min(2 * LINE_LIMIT)];
    let text = String::from_utf16_lossy(head);
    Some(ReferenceMatch {
        line: start.line,
        character: start.character,
        length: to - start.character,
        text: text.chars().take(LINE_LIMIT).collect(),
    })
}

/// The references `locations` as the files of the worktree at `dir` holding them, in path
/// order, each match on its line in line order with that line's text. `buffer` gives an open
/// file's text (the server's answer is about it, unsaved edits included); the others are read
/// from disk. One outside the worktree, or past its file's text, is left out.
pub fn reference_files(
    dir: &Path,
    locations: &[Location],
    buffer: impl Fn(&str) -> Option<String>,
) -> Vec<ReferenceFile> {
    let Ok(root) = canonical(dir) else {
        return Vec::new();
    };
    let mut by_file: BTreeMap<String, Vec<&Location>> = BTreeMap::new();
    for location in locations {
        if let Some(rel) = inside(&root, &location.path) {
            by_file.entry(rel).or_default().push(location);
        }
    }
    let file = |(path, found): (String, Vec<&Location>)| {
        let doc = (buffer(&path).or_else(|| disk_text(&root, &path))).map(|text| Doc::new(&text));
        let lines = doc.as_ref().map(Doc::lines);
        let mut matches: Vec<ReferenceMatch> = (found.iter())
            .filter_map(|location| on_line(lines.as_deref(), location))
            .collect();
        matches.sort_by_key(|m| (m.line, m.character));
        matches.dedup();
        (!matches.is_empty()).then_some(ReferenceFile { path, matches })
    };
    by_file.into_iter().filter_map(file).collect()
}

/// The definitions `locations`: a file of the worktree at `dir` by its path there; one outside
/// it by its resolved absolute path, when it is a regular file (Q5), also returned as the paths
/// the session may open. Anything else (gone, not UTF-8) is left out.
pub fn definitions(dir: &Path, locations: &[Location]) -> (Vec<DefinitionLocation>, Vec<PathBuf>) {
    let (mut found, mut named) = (Vec::new(), Vec::new());
    let Ok(root) = canonical(dir) else {
        return (found, named);
    };
    for location in locations {
        let at = |path, external| DefinitionLocation {
            path,
            line: location.start.line,
            character: location.start.character,
            external,
        };
        if let Some(rel) = inside(&root, &location.path) {
            found.push(at(rel, false));
            continue;
        }
        let Ok(real) = canonical(&location.path) else {
            continue;
        };
        let text = real.to_str().map(str::to_owned);
        if let Some(text) = text.filter(|_| real.metadata().is_ok_and(|m| m.is_file())) {
            found.push(at(text, true));
            named.push(real);
        }
    }
    (found, named)
}

/// `find_references`' `symbol`, checked once for either answer: 1 to 256 bytes on one line,
/// without a NUL.
pub fn check_symbol(symbol: &str) -> io::Result<()> {
    let blank = symbol.trim().is_empty();
    if blank || symbol.len() > search::QUERY_LIMIT || symbol.contains(['\n', '\r', '\0']) {
        return Err(io::Error::other(format!(
            "search for 1 to {} bytes on one line",
            search::QUERY_LIMIT
        )));
    }
    Ok(())
}

/// The references `files` cut to fit [`REPLY_BUDGET`] bytes as JSON, in their order, and
/// whether there were more: any cut, or `more` already. Each file is counted with its path,
/// each match whole.
pub fn within_budget(files: Vec<ReferenceFile>, more: bool) -> (Vec<ReferenceFile>, bool) {
    fn size(value: &impl serde::Serialize) -> usize {
        serde_json::to_vec(value).map_or(usize::MAX, |json| json.len())
    }
    let mut used: usize = 0;
    let mut kept = Vec::with_capacity(files.len());
    for file in files {
        // `{"path":…,"matches":[…]},`: its path and the punctuation around it, the list's too.
        used = used.saturating_add(size(&file.path)).saturating_add(26);
        let mut matches = Vec::with_capacity(file.matches.len());
        for found in file.matches {
            used = used.saturating_add(size(&found)).saturating_add(1);
            if used > REPLY_BUDGET {
                break;
            }
            matches.push(found);
        }
        if !matches.is_empty() {
            kept.push(ReferenceFile {
                path: file.path,
                matches,
            });
        }
        if used > REPLY_BUDGET {
            return (kept, true);
        }
    }
    (kept, more)
}

/// The whole-word, case-sensitive matches of `symbol` in the worktree at `dir` (`plain`: a
/// folder project's empty repository, as `hive::search`): `git grep -w -F` over tracked files
/// and untracked ones not ignored, binary ones skipped, in path order, the first match of each
/// line, at most [`REFERENCES_LIMIT`] (whether there were more). Dropped, its git is killed
/// (`cancel_query`). `symbol` checked first ([`check_symbol`]).
pub async fn text_matches(
    dir: &Path,
    plain: Option<&Path>,
    symbol: &str,
) -> io::Result<(Vec<ReferenceFile>, bool)> {
    check_symbol(symbol)?;
    let mut command = tokio::process::Command::from(git::command_in(dir, plain)?);
    command
        .args([
            "grep",
            "-n",
            "--column",
            "-I",
            "-w",
            "-F",
            "-z",
            "--untracked",
        ])
        .args(["--no-color", "--full-name", "-e", symbol])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command.spawn()?;
    // Both piped above: always there.
    let piped = child.stdout.take().zip(child.stderr.take());
    let (out, err) = piped.ok_or(io::ErrorKind::BrokenPipe)?;
    let (mut found, mut why) = (Vec::new(), Vec::new());
    // `out` is closed once read, past the limit too: git ends on the broken pipe, and its error
    // output with it.
    let read = async { out.take(OUTPUT_LIMIT).read_to_end(&mut found).await };
    let failed = async { err.take(ERROR_LIMIT).read_to_end(&mut why).await };
    let (read, failed) = tokio::join!(read, failed);
    read?;
    failed?;
    let status = child.wait().await?;
    let full = found.len() as u64 == OUTPUT_LIMIT;
    // 1: nothing matched.
    if !full && !matches!(status.code(), Some(0 | 1)) {
        let why = String::from_utf8_lossy(&why);
        return Err(io::Error::other(format!("git grep failed: {}", why.trim())));
    }
    let (files, more) = parse(&found, symbol);
    Ok((files, more || full))
}

fn split_once(bytes: &[u8], at: u8) -> Option<(&[u8], &[u8])> {
    let i = bytes.iter().position(|&b| b == at)?;
    Some((&bytes[..i], &bytes[i + 1..]))
}

/// Parses `git grep -n --column -z`: `path\0line\0column\0text\n` per line (a path may hold any
/// byte but NUL; the column is the first match's byte, from 1), grouped by file, at most
/// [`REFERENCES_LIMIT`] lines, and whether there were more.
fn parse(out: &[u8], symbol: &str) -> (Vec<ReferenceFile>, bool) {
    let length = u32::try_from(symbol.encode_utf16().count()).unwrap_or(u32::MAX);
    let mut files: Vec<ReferenceFile> = Vec::new();
    let mut count = 0;
    let mut rest = out;
    let number = |bytes: &[u8]| std::str::from_utf8(bytes).ok()?.parse::<u32>().ok();
    // Each record takes at least one byte: bounded by the input, it ends.
    for _ in 0..out.len() {
        let Some((path, after)) = split_once(rest, 0) else {
            break;
        };
        let Some((line, after)) = split_once(after, 0) else {
            break;
        };
        let Some((column, after)) = split_once(after, 0) else {
            break;
        };
        let (text, after) = split_once(after, b'\n').unwrap_or((after, &[]));
        rest = after;
        let (Some(line), Some(column)) = (number(line), number(column)) else {
            continue;
        };
        let (Some(line), Some(column)) = (line.checked_sub(1), column.checked_sub(1)) else {
            continue;
        };
        // Its place counted in the raw bytes before it: past the line, or after bytes that are
        // not UTF-8 (a lossy text would count them otherwise), it is left out.
        let before = text.get(..column as usize).map(std::str::from_utf8);
        let Some(Ok(before)) = before else {
            continue;
        };
        if count == REFERENCES_LIMIT {
            return (files, true);
        }
        count += 1;
        let text = String::from_utf8_lossy(text.strip_suffix(b"\r").unwrap_or(text));
        let found = ReferenceMatch {
            line,
            character: u32::try_from(before.encode_utf16().count()).unwrap_or(u32::MAX),
            length,
            text: text.chars().take(LINE_LIMIT).collect(),
        };
        let path = String::from_utf8_lossy(path);
        match files.last_mut() {
            Some(file) if file.path == path => file.matches.push(found),
            _ => files.push(ReferenceFile {
                path: path.into_owned(),
                matches: vec![found],
            }),
        }
    }
    (files, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(line: u32, character: u32) -> Position {
        Position { line, character }
    }

    fn found(line: u32, character: u32, length: u32, text: &str) -> ReferenceMatch {
        ReferenceMatch {
            line,
            character,
            length,
            text: text.into(),
        }
    }

    #[test]
    fn locations_links_and_lists_are_read_and_cut_to_their_most() {
        let range = |line| json!({"start": {"line": line, "character": 1}, "end": {"line": line, "character": 4}});
        let one = json!({"uri": "file:///w/a.rs", "range": range(2)});
        let place = |path: &str, line| Location {
            path: path.into(),
            start: at(line, 1),
            end: at(line, 4),
        };
        assert_eq!(
            locations(one.clone(), 5),
            (vec![place("/w/a.rs", 2)], false)
        );
        let link = json!({"targetUri": "file:///x/b.rs", "targetRange": range(0), "targetSelectionRange": range(7)});
        let bare = json!({"targetUri": "file:///x/c.rs", "targetRange": range(3)});
        let bad = [
            json!({"uri": "http://x", "range": range(0)}),
            json!({"uri": "file:///y"}),
            json!(3),
        ];
        let list = Value::Array([vec![one, link, bare], bad.to_vec()].concat());
        let (found, more) = locations(list.clone(), 10);
        let expected = vec![
            place("/w/a.rs", 2),
            place("/x/b.rs", 7),
            place("/x/c.rs", 3),
        ];
        assert_eq!((found, more), (expected, false));
        assert!(locations(list, 2).1);
        assert_eq!(locations(Value::Null, 2), (vec![], false));
    }

    #[test]
    fn references_are_the_worktrees_files_each_match_on_its_line() {
        let tmp = tempfile::tempdir().unwrap();
        let (w, out) = (tmp.path().join("w"), tmp.path().join("out.rs"));
        std::fs::create_dir_all(w.join("src")).unwrap();
        std::fs::write(w.join("src/b.rs"), "fn b() {}\r\n  b();\n").unwrap();
        std::fs::write(w.join("big.rs"), "x".repeat(file::TEXT_LIMIT as usize + 1)).unwrap();
        std::fs::write(&out, "b").unwrap();
        // On disk an older text: the buffer is what the server answered about.
        std::fs::write(w.join("a.rs"), "old").unwrap();
        let long = format!("{}é b", "é".repeat(400));
        let place = |path: PathBuf, start: Position, end: Position| Location { path, start, end };
        let locations = [
            place(w.join("src/b.rs"), at(1, 2), at(1, 3)),
            place(w.join("src/b.rs"), at(0, 3), at(0, 4)),
            place(w.join("src/b.rs"), at(0, 3), at(0, 4)),
            // Past its line, its text, a range ending on another line or before its start.
            place(w.join("src/b.rs"), at(0, 10), at(0, 11)),
            // At its line's very end: kept, empty.
            place(w.join("src/b.rs"), at(0, 9), at(0, 9)),
            place(w.join("src/b.rs"), at(5, 0), at(5, 1)),
            place(w.join("src/b.rs"), at(1, 4), at(2, 0)),
            place(w.join("src/../src/b.rs"), at(1, 0), at(0, 0)),
            place(w.join("a.rs"), at(0, 402), at(0, 403)),
            place(w.join("big.rs"), at(3, 1), at(3, 2)),
            place(w.join("big.rs"), at(4, 1), at(5, 2)),
            place(out.clone(), at(0, 0), at(0, 1)),
            place(w.join("gone.rs"), at(0, 0), at(0, 1)),
            place(w.clone(), at(0, 0), at(0, 1)),
        ];
        let buffer = |path: &str| (path == "a.rs").then(|| long.clone());
        let files = reference_files(&w, &locations, buffer);
        let clipped: String = long.chars().take(LINE_LIMIT).collect();
        let expected = vec![
            ReferenceFile {
                path: "a.rs".into(),
                matches: vec![found(0, 402, 1, &clipped)],
            },
            // Too large to read: as the server said.
            ReferenceFile {
                path: "big.rs".into(),
                matches: vec![found(3, 1, 1, ""), found(4, 1, 0, "")],
            },
            ReferenceFile {
                path: "src/b.rs".into(),
                matches: vec![
                    found(0, 3, 1, "fn b() {}"),
                    found(0, 9, 0, "fn b() {}"),
                    found(1, 0, 6, "  b();"),
                    found(1, 2, 1, "  b();"),
                    found(1, 4, 2, "  b();"),
                ],
            },
        ];
        assert_eq!(files, expected);
        assert_eq!(
            reference_files(&tmp.path().join("none"), &locations, buffer),
            vec![]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_definition_outside_the_worktree_is_its_resolved_regular_file() {
        let tmp = tempfile::tempdir().unwrap();
        let (w, lib) = (tmp.path().join("w"), tmp.path().join("lib"));
        std::fs::create_dir_all(&w).unwrap();
        std::fs::create_dir_all(lib.join("dir")).unwrap();
        std::fs::write(w.join("a.rs"), "a").unwrap();
        std::fs::write(lib.join("std.rs"), "s").unwrap();
        std::os::unix::fs::symlink(lib.join("std.rs"), lib.join("link.rs")).unwrap();
        let place = |path: PathBuf| Location {
            path,
            start: at(2, 5),
            end: at(2, 6),
        };
        let locations = [
            place(w.join("a.rs")),
            place(lib.join("link.rs")),
            place(lib.join("dir")),
            place(lib.join("gone.rs")),
        ];
        let (found, named) = definitions(&w, &locations);
        let real = canonical(&lib.join("std.rs")).unwrap();
        let at = |path: &str, external| DefinitionLocation {
            path: path.into(),
            line: 2,
            character: 5,
            external,
        };
        let shown = real.to_str().unwrap();
        assert_eq!(found, vec![at("a.rs", false), at(shown, true)]);
        assert_eq!(named, vec![real]);
        let none = definitions(&tmp.path().join("none"), &locations);
        assert_eq!(none, (vec![], vec![]));
    }

    #[test]
    fn git_grep_lines_are_parsed_into_files_with_utf16_columns() {
        let out = "a.rs\x001\x004\x00let show = 1;\na.rs\x003\x004\x00é show\nb c.rs\x0010\x001\x00show\n";
        let (files, more) = parse(out.as_bytes(), "show");
        let expected = vec![
            ReferenceFile {
                path: "a.rs".into(),
                matches: vec![found(0, 3, 4, "let show = 1;"), found(2, 2, 4, "é show")],
            },
            ReferenceFile {
                path: "b c.rs".into(),
                matches: vec![found(9, 0, 4, "show")],
            },
        ];
        assert_eq!((files, more), (expected, false));
        // A bad number, a line 0, a column past the text or after bytes that are not UTF-8 is
        // skipped; a cut record ends the list; a CRLF line's `\r` is no text.
        let odd = b"a\x00x\x001\x00t\nb\x000\x001\x00t\nc\x001\x009\x00t\ne\x001\x003\x00\xff t\nf\x002\x003\x00\xc3\xa9t\r\nd\x001";
        let (files, _) = parse(odd, "t");
        // A record cut after its line number ends the list too.
        assert_eq!(parse(b"a\x001\x00", "t"), (vec![], false));
        assert_eq!(
            files,
            vec![ReferenceFile {
                path: "f".into(),
                matches: vec![found(1, 1, 1, "ét")],
            }]
        );
        let long = format!("a\x001\x001\x00{}\n", "é".repeat(LINE_LIMIT + 5));
        let (files, _) = parse(long.as_bytes(), "é");
        assert_eq!(files[0].matches[0].text.chars().count(), LINE_LIMIT);
        let many = "a\x001\x001\x00t\n".repeat(REFERENCES_LIMIT);
        let (files, more) = parse(many.as_bytes(), "t");
        assert_eq!((files[0].matches.len(), more), (REFERENCES_LIMIT, false));
        let more = "a\x001\x001\x00t\n".repeat(REFERENCES_LIMIT + 1);
        let (files, truncated) = parse(more.as_bytes(), "t");
        assert_eq!(
            (files[0].matches.len(), truncated),
            (REFERENCES_LIMIT, true)
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn text_matches_are_whole_words_of_the_case_asked() {
        let dir = tempfile::tempdir().unwrap();
        let init = git::command(dir.path())
            .unwrap()
            .args(["init", "-q"])
            .status();
        assert!(init.unwrap().success());
        std::fs::write(dir.path().join("a.ts"), "show(); shows\nShow show\n").unwrap();
        std::fs::write(dir.path().join("b.bin"), b"show\0").unwrap();
        let (files, more) = text_matches(dir.path(), None, "show").await.unwrap();
        let expected = vec![ReferenceFile {
            path: "a.ts".into(),
            matches: vec![found(0, 0, 4, "show(); shows"), found(1, 5, 4, "Show show")],
        }];
        assert_eq!((files, more), (expected, false));
        assert_eq!(
            text_matches(dir.path(), None, "nothing").await.unwrap(),
            (vec![], false)
        );
        // A word of exactly the most bytes is looked for.
        let longest = "x".repeat(search::QUERY_LIMIT);
        let none = text_matches(dir.path(), None, &longest).await.unwrap();
        assert_eq!(none, (vec![], false));
        // Past the most lines: the first ones, and more said.
        let many = "many\n".repeat(REFERENCES_LIMIT + 1);
        std::fs::write(dir.path().join("many.txt"), many).unwrap();
        let (files, more) = text_matches(dir.path(), None, "many").await.unwrap();
        assert_eq!((files[0].matches.len(), more), (REFERENCES_LIMIT, true));
        for bad in [
            "",
            " ",
            "a\nb",
            "a\rb",
            "a\0b",
            &"x".repeat(search::QUERY_LIMIT + 1),
        ] {
            let err = text_matches(dir.path(), None, bad).await.unwrap_err();
            assert_eq!(
                err.to_string(),
                "search for 1 to 256 bytes on one line",
                "{bad:?}"
            );
        }
        let outside = tempfile::tempdir().unwrap();
        let err = text_matches(outside.path(), None, "show")
            .await
            .unwrap_err();
        // It says why, in git's own words.
        let why = err.to_string();
        let said = why.strip_prefix("git grep failed: ").map(str::trim);
        assert!(said.is_some_and(|said| !said.is_empty()), "{why}");
    }

    #[test]
    fn a_request_that_failed_is_outdated_or_no_server() {
        assert_eq!(Located::after(&QueryError::Outdated), Located::Outdated);
        let failed = QueryError::Failed("no".into());
        assert_eq!(Located::after(&failed), Located::NoServer);
    }

    #[test]
    fn a_reply_keeps_within_its_byte_budget_whatever_its_paths_and_text() {
        // Long paths and control characters (six bytes each as JSON) in every match.
        let text: String = "\u{1}".repeat(LINE_LIMIT);
        let file = |i: usize| ReferenceFile {
            path: format!("{}{i}\u{2}", "p".repeat(4000)),
            matches: vec![found(0, 0, 1, &text)],
        };
        let files: Vec<ReferenceFile> = (0..REFERENCES_LIMIT).map(file).collect();
        let whole = serde_json::to_vec(&files).unwrap().len();
        assert!(whole > REPLY_BUDGET, "{whole}");
        let (kept, cut) = within_budget(files.clone(), false);
        assert!(cut);
        let size = serde_json::to_vec(&kept).unwrap().len();
        assert!(
            size <= REPLY_BUDGET && size > REPLY_BUDGET - 12_000,
            "{size}"
        );
        assert_eq!(kept[..], files[..kept.len()]);
        // Within it: as they were.
        let few: Vec<ReferenceFile> = (0..10).map(file).collect();
        assert_eq!(within_budget(few.clone(), false), (few.clone(), false));
        // More already (the server's, past its most): still said.
        assert_eq!(within_budget(few.clone(), true), (few, true));
        // A file of exactly the budget is kept whole, and nothing more said.
        let one = found(0, 0, 1, "t");
        let each = serde_json::to_vec(&one).unwrap().len() + 1;
        let exact = ReferenceFile {
            path: "p".repeat(REPLY_BUDGET - 28 - each),
            matches: vec![one],
        };
        let whole = vec![exact];
        assert_eq!(within_budget(whole.clone(), false), (whole, false));
        // A file cut inside its matches keeps those that fit.
        let many = vec![ReferenceFile {
            path: "a".into(),
            matches: vec![found(0, 0, 1, &text); REFERENCES_LIMIT],
        }];
        let (kept, cut) = within_budget(many, false);
        assert!(cut && kept.len() == 1 && kept[0].matches.len() < REFERENCES_LIMIT);
        assert!(serde_json::to_vec(&kept).unwrap().len() <= REPLY_BUDGET);
        assert!(check_symbol("ok").is_ok());
    }

    #[test]
    fn a_line_is_clipped_on_a_character_and_unread_files_keep_the_servers_range() {
        let units: Vec<u16> = "😀".repeat(LINE_LIMIT + 1).encode_utf16().collect();
        let lines = [units.as_slice()];
        let location = Location {
            path: "/a".into(),
            start: at(0, 0),
            end: at(0, 2),
        };
        let one = on_line(Some(&lines), &location).unwrap();
        assert_eq!(one.text, "😀".repeat(LINE_LIMIT));
        assert_eq!(one.length, 2);
        let backwards = Location {
            start: at(3, 5),
            end: at(3, 2),
            ..location
        };
        assert_eq!(on_line(None, &backwards), Some(found(3, 5, 0, "")));
    }
}

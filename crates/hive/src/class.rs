//! What a changed file is to someone reading the changes (37.14, #37): code, tests, documents
//! and settings, or nothing to read (written by a tool, or only renamed). Rules on its path, the
//! repository's `linguist-generated` attribute and its first bytes, no model. They are
//! conservative: when in doubt, it is code, since what is wrongly folded may go unread. So a mark
//! counts only when the side compared with had it already: a change cannot fold itself.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::{self, Read};
use std::path::Path;
use std::process::Command;
use std::sync::Once;
use std::time::Duration;

use hive_protocol::FileClass;

use crate::git::{self, Stdout, TIME_LIMIT};

/// The first bytes of a file looked at for a tool's header.
const HEAD: usize = 2048;
/// The most bytes of the base's files read for their headers in a listing, the smallest first:
/// past it, a file is taken to have none.
const HEADS: u64 = 32 << 20;
/// What git may print around each object of a batch: its size, or its id and `missing`.
const LINE: u64 = 128;
/// The longest git may take to tell the attributes, which are optional and come from files
/// anyone on this machine can put there.
const ATTRIBUTES_LIMIT: Duration = Duration::from_secs(3);
/// The most git may print of the attributes: a listing's paths fit in its message.
const ATTRIBUTES: u64 = 16 << 20;

/// Lockfiles, by name.
const LOCKFILES: &[&str] = &[
    ".terraform.lock.hcl",
    "Cargo.lock",
    "Cartfile.resolved",
    "Gemfile.lock",
    "MODULE.bazel.lock",
    "Package.resolved",
    "Pipfile.lock",
    "Podfile.lock",
    "bun.lock",
    "bun.lockb",
    "composer.lock",
    "deno.lock",
    "flake.lock",
    "go.sum",
    "go.work.sum",
    "gradle.lockfile",
    "mix.lock",
    "npm-shrinkwrap.json",
    "package-lock.json",
    "packages.lock.json",
    "pdm.lock",
    "pixi.lock",
    "pnpm-lock.yaml",
    "poetry.lock",
    "pubspec.lock",
    "uv.lock",
    "yarn.lock",
];

/// How the files code generators and minifiers write end.
const GENERATED: &[&str] = &[
    ".css.map",
    ".freezed.dart",
    ".g.cs",
    ".g.dart",
    ".js.map",
    ".min.css",
    ".min.js",
    ".pb.cc",
    ".pb.go",
    ".pb.h",
    ".pb.swift",
    "_pb2.py",
    "_pb2.pyi",
    "_pb2_grpc.py",
];

/// Folders that hold tests in every language.
const TEST_FOLDERS: &[&str] = &[
    "__mocks__",
    "__snapshots__",
    "__tests__",
    "Tests",
    "e2e",
    "test",
    "testdata",
    "tests",
];

/// How each language's test files end: the extensions, then the endings of the name before them.
const TEST_ENDINGS: &[(&[&str], &[&str])] = &[
    (
        &["cjs", "cts", "js", "jsx", "mjs", "mts", "ts", "tsx"],
        &[".cy", ".e2e", ".spec", ".test", ".test-d"],
    ),
    (&["rs"], &["_test", "_tests"]),
    (&["go", "py", "dart", "exs"], &["_test"]),
    (&["rb"], &["_spec", "_test"]),
    (
        &["c", "cc", "cpp", "cxx"],
        &["_test", "_tests", "_unittest"],
    ),
    (&["cs", "java", "kt", "php"], &["Test", "Tests"]),
    (&["scala"], &["Spec", "Test"]),
    (&["swift"], &["Tests"]),
];

/// Documents, and settings: by extension.
const DOCS: &[&str] = &[
    "adoc",
    "cfg",
    "conf",
    "ini",
    "json",
    "json5",
    "jsonc",
    "markdown",
    "md",
    "mdx",
    "plist",
    "properties",
    "rst",
    "toml",
    "txt",
    "yaml",
    "yml",
];

/// Documents and settings without an extension that says so, by name in any case.
const DOC_NAMES: &[&str] = &[
    "authors",
    "changelog",
    "codeowners",
    "contributing",
    "contributors",
    "copying",
    "go.mod",
    "licence",
    "license",
    "notice",
    "readme",
];

/// A changed file on the side it is compared with: none for one that was not there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Was {
    /// Its path there: a renamed file's old one.
    pub path: Vec<u8>,
    /// Its content's id, when it was a regular file.
    pub blob: Option<String>,
    /// Renamed, and neither its content nor its mode changed.
    pub moved: bool,
}

/// The side a listing is compared with.
pub struct Base<'a> {
    /// The worktree listed.
    pub dir: &'a Path,
    /// The commit or the tree compared with.
    pub tree: &'a str,
    /// Git in `dir` with that side's objects, for a read Hive makes on its own
    /// ([`git::background`]).
    pub git: &'a dyn Fn() -> io::Result<Command>,
}

/// What says who writes a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    /// `linguist-generated`: a tool.
    Attribute,
    /// A tool's header.
    Header,
    /// `-linguist-generated`: a person, whatever else says.
    Person,
}

/// The class of the file `path` (`/`-separated, relative to its worktree), renamed with nothing
/// in it changed from `moved`. `generated` is what its marks say, when they do: they win over
/// its name.
pub fn of(path: &str, moved: Option<&str>, generated: Option<bool>) -> FileClass {
    let named = by_name(path);
    // A move can put a file to use (a text made a workflow, a hook): that is to be read.
    let hidden = path.split('/').any(|part| part.starts_with('.'));
    if moved.is_some_and(|from| by_name(from) == named) && !hidden {
        return FileClass::Renamed;
    }
    match (generated, named) {
        // The rules themselves are always to be read.
        (Some(true), _) if path.rsplit('/').next() != Some(".gitattributes") => {
            FileClass::Generated
        }
        // The repository says a person writes it, whatever its name.
        (Some(false), FileClass::Generated) => FileClass::Code,
        _ => named,
    }
}

/// The class of each of `files`: its path in the worktree, and what it was on the side `base`.
///
/// A mark (the attribute, a header) counts only when the base had it, on a file that was there:
/// one a change adds folds nothing. It must also still be there, so what a person took over is
/// read, and `-linguist-generated` counts on either side. What git cannot tell leaves the names alone.
pub fn classes(base: &Base, files: &[(&[u8], Option<&Was>)]) -> Vec<FileClass> {
    let of = |(path, was): (&[u8], Option<&Was>), mark: Option<Mark>| {
        let moved = was.filter(|was| was.moved);
        let moved = moved.map(|was| String::from_utf8_lossy(&was.path));
        let generated = mark.map(|mark| mark != Mark::Person);
        of(&String::from_utf8_lossy(path), moved.as_deref(), generated)
    };
    let mut marks = marks(base, files).unwrap_or_else(|_| {
        warn(&WARNED);
        vec![None; files.len()]
    });
    // What would be folded is asked of the worktree too; a mark that cannot be is not believed.
    let folded = files
        .iter()
        .zip(&marks)
        .map(|(file, mark)| of(*file, *mark) == FileClass::Generated && readable(base.dir, file.0));
    let folded: Vec<bool> = folded.collect();
    let asked = files.iter().zip(&folded).filter(|(_, folded)| **folded);
    let now = git::background(base.dir)
        .and_then(|git| attributes(git, None, asked.map(|((path, _), _)| *path)))
        .inspect_err(|_| warn(&WARNED));
    let still = |path: &[u8]| {
        let head = head(&base.dir.join(git::os_string(path)));
        says_generated(&head, is_markup(&String::from_utf8_lossy(path)))
    };
    for (((path, _), folded), mark) in files.iter().zip(folded).zip(&mut marks) {
        *mark = match (now.as_ref().map(|now| now.get(*path)), *mark) {
            (Ok(Some(false)), _) | (_, Some(Mark::Person)) => Some(Mark::Person),
            (Ok(_), Some(Mark::Header)) if folded && still(path) => Some(Mark::Header),
            (Ok(Some(true)), Some(Mark::Attribute)) => Some(Mark::Attribute),
            _ => None,
        };
    }
    let classed = files.iter().zip(marks).map(|(file, mark)| of(*file, mark));
    classed.collect()
}

/// Whether [`warn`] spoke: an old git fails at every listing.
static WARNED: Once = Once::new();

/// Says that marks cannot be read, without a path, unless it was `said`.
fn warn(said: &Once) {
    said.call_once(|| {
        crate::json_store::warn(
            "git cannot tell which changed files are generated: going by their names",
        );
    });
}

/// What the side `base` says of each of `files`.
fn marks(base: &Base, files: &[(&[u8], Option<&Was>)]) -> io::Result<Vec<Option<Mark>>> {
    let there = |(path, was): &(&[u8], Option<&Was>)| match was {
        Some(was) => was.path.clone(),
        None => path.to_vec(),
    };
    let paths: Vec<Vec<u8>> = files.iter().map(there).collect();
    let git = (base.git)()?;
    let asked = paths.iter().map(Vec::as_slice);
    let set = attributes(git, Some(base.tree), asked)?;
    let trusted = !set.values().any(|&set| set) || !local_rules(base.dir)?;
    let mark = |(path, (_, was)): (&Vec<u8>, &(&[u8], Option<&Was>))| match set.get(path)? {
        true => (was.is_some() && trusted).then_some(Mark::Attribute),
        false => Some(Mark::Person),
    };
    let mut marks: Vec<Option<Mark>> = paths.iter().zip(files).map(mark).collect();
    // A header is read only when it decides.
    let undecided = marks.iter().zip(files).enumerate();
    let blobs = undecided.filter_map(|(i, (mark, (path, was)))| {
        let was = was.filter(|was| mark.is_none() && !was.moved)?;
        let named = by_name(&String::from_utf8_lossy(path));
        let blob = was.blob.as_deref()?;
        (named != FileClass::Generated).then_some((i, blob))
    });
    for (i, head) in heads(base, &blobs.collect::<Vec<_>>())? {
        if says_generated(&head, is_markup(&String::from_utf8_lossy(&paths[i]))) {
            marks[i] = Some(Mark::Header);
        }
    }
    Ok(marks)
}

/// Whether the repository at `dir` has attributes of this machine alone (`info/attributes`),
/// which git mixes with the base's and no diff shows.
fn local_rules(dir: &Path) -> io::Result<bool> {
    let args = [
        "rev-parse",
        "--path-format=absolute",
        "--git-path",
        "info/attributes",
    ];
    let out = run(git::background(dir)?, &args, &[], 65_536, TIME_LIMIT)?;
    let path = git::os_string(out.trim_ascii_end());
    Ok(Path::new(&path).symlink_metadata().is_ok())
}

/// Whether git can read the attributes of `path` in the worktree at `dir`, and there alone: no
/// folder above it is a link, and no `.gitattributes` there is anything but a file (a FIFO would
/// never answer).
fn readable(dir: &Path, path: &[u8]) -> bool {
    let path = dir.join(git::os_string(path));
    let folders = path.ancestors().skip(1);
    folders.take_while(|f| f.starts_with(dir)).all(|folder| {
        let linked = folder != dir && folder.is_symlink();
        let rules = folder.join(".gitattributes").symlink_metadata();
        !linked && rules.map_or(true, |rules| rules.is_file())
    })
}

/// Runs `git`, given its folder and options, with `args` and `input`.
fn run(
    mut git: Command,
    args: &[&str],
    input: &[u8],
    most: u64,
    time: Duration,
) -> io::Result<Vec<u8>> {
    git.args(args);
    let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    git::limited(git, "git", &args, input, &[0], Stdout::Max(most), time)
}

/// The class `path`'s name and folders tell.
fn by_name(path: &str) -> FileClass {
    let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
    let (stem, extension) = name.rsplit_once('.').unwrap_or((name, ""));
    let extension = extension.to_ascii_lowercase();
    if LOCKFILES.contains(&name) || GENERATED.iter().any(|end| name.ends_with(end)) {
        FileClass::Generated
    } else if folders.split('/').any(|f| TEST_FOLDERS.contains(&f))
        || is_test(name, stem, &extension)
    {
        FileClass::Tests
    } else if name.starts_with('.')
        || (DOCS.contains(&extension.as_str()) && name != "CMakeLists.txt")
        || DOC_NAMES.contains(&name.to_ascii_lowercase().as_str())
    {
        FileClass::Docs
    } else {
        FileClass::Code
    }
}

/// Whether a file's name is the one its language gives a test.
fn is_test(name: &str, stem: &str, extension: &str) -> bool {
    let ends = |endings: &[&str]| endings.iter().any(|end| stem.ends_with(end));
    matches!(name, "conftest.py" | "tests.rs")
        || extension == "snap"
        || (extension == "py" && stem.starts_with("test_"))
        || TEST_ENDINGS
            .iter()
            .any(|(extensions, endings)| extensions.contains(&extension) && ends(endings))
}

/// Whether the comments of `path` are only `<!-- -->`: its `#` and `*` are headings and lists.
fn is_markup(path: &str) -> bool {
    let extension = path.rsplit('.').next().unwrap_or_default();
    ["htm", "html", "markdown", "md", "mdx", "xml"]
        .iter()
        .any(|markup| extension.eq_ignore_ascii_case(markup))
}

/// How a comment starts and, when it goes on over lines, how it ends.
const COMMENTS: &[(&str, &str)] = &[
    ("/*", "*/"),
    ("(*", "*)"),
    ("{-", "-}"),
    ("\"\"\"", "\"\"\""),
    ("'''", "'''"),
    ("//", ""),
    ("--", ""),
    ("#", ""),
    (";", ""),
    ("%", ""),
];
/// The same in a document.
const MARKUP_COMMENTS: &[(&str, &str)] = &[("<!--", "-->")];
/// The lines that may come before a file's first comment.
const PROLOGUE: &[&str] = &["<?", "<!doctype"];

/// Whether a file starting with `head` opens with a tool's header: a line of its first comments,
/// before anything else, that is one ([`is_header`]). A line cut at the end of `head` is not read.
fn says_generated(head: &[u8], markup: bool) -> bool {
    if head.contains(&0) {
        return false;
    }
    let whole = match head.iter().rposition(|&b| b == b'\n') {
        Some(end) if head.len() >= HEAD => &head[..end],
        _ => head,
    };
    let text = String::from_utf8_lossy(whole).to_lowercase();
    let comments = if markup { MARKUP_COMMENTS } else { COMMENTS };
    let mut block = None;
    // The line before says the file is generated: this one may ask to leave it alone.
    let mut said = false;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        let opened = || {
            let mut kinds = comments.iter();
            kinds.find_map(|(start, end)| Some((line.strip_prefix(start)?, *end)))
        };
        let (text, end) = match block.map(|end| (line, end)).or_else(opened) {
            Some(comment) => comment,
            None if line.is_empty() || PROLOGUE.iter().any(|p| line.starts_with(p)) => continue,
            None => return false,
        };
        let line = bare(text);
        if is_header(line) || (said && only_asks(line)) {
            return true;
        }
        said = generated_file(line).is_some();
        block = (!end.is_empty() && !text.contains(end)).then_some(end);
    }
    false
}

/// What a header asks, at its end.
const HANDS_OFF: &[&str] = &["do not edit", "do not modify", "don't edit"];
/// What may follow it there.
const BY_HAND: &[&str] = &["", "by hand", "directly", "it", "manually", "this file"];
/// How a header starts that also asks to be left alone.
const SAYS: &[&str] = &[
    "auto generated",
    "auto-generated",
    "autogenerated",
    "automatically generated",
    "code generated",
    "generated by",
    "generated code",
    "generated file",
    "generated from",
];
/// What a comment line, in lower case, says without its marks.
fn bare(text: &str) -> &str {
    text.trim_start_matches(|c: char| c.is_whitespace() || "/!*#-;%=".contains(c))
        .trim_end_matches(|c: char| !c.is_alphanumeric() && c != '`')
}

/// Whether `text` ends asking to be left alone ("do not edit", "do not modify by hand").
fn asks(text: &str) -> bool {
    HANDS_OFF.iter().any(|phrase| {
        let after = text.rfind(phrase).map(|at| &text[at + phrase.len()..]);
        after.is_some_and(|after| BY_HAND.contains(&after.trim()))
    })
}

/// Whether the comment line `text` starts with that.
fn only_asks(text: &str) -> bool {
    HANDS_OFF.iter().any(|phrase| text.starts_with(phrase)) && asks(text)
}

/// What the comment line `text` says after "This file is generated". Alone it is no header: a
/// tool that starts a file for a person to go on with says it too (`gradle init`).
fn generated_file(text: &str) -> Option<&str> {
    let rest = text
        .strip_prefix("this file is ")
        .or_else(|| text.strip_prefix("this file was "))?;
    let rest = ["automatically ", "auto-", "auto ", "auto"]
        .iter()
        .find_map(|auto| rest.strip_prefix(auto))
        .unwrap_or(rest);
    let rest = rest.strip_prefix('@').unwrap_or(rest);
    rest.strip_prefix("generated")
}

/// Whether the comment line `text` ([`bare`]) has the shape of a tool's header, not of a
/// sentence about one.
fn is_header(text: &str) -> bool {
    // C#'s, whose closing bracket was cut; and bindgen's, which asks nothing.
    if text == "<auto-generated" || text.starts_with("automatically generated by rust-bindgen ") {
        return true;
    }
    if let Some(rest) = text.strip_prefix("@generated") {
        let next = rest.trim_start_matches(|c: char| !c.is_alphanumeric() && c != '`');
        return rest.is_empty()
            || [" by ", " from ", " signedsource<<"]
                .iter()
                .any(|how| rest.starts_with(how))
            || only_asks(next);
    }
    let said = SAYS.iter().find_map(|says| text.strip_prefix(says));
    said.or_else(|| generated_file(text)).is_some_and(|rest| {
        // The whole word.
        !rest.starts_with(|c: char| c.is_alphanumeric()) && asks(rest)
    })
}

/// The first bytes of the file at `path`; none when it is not a regular file that can be read.
fn head(path: &Path) -> Vec<u8> {
    let mut bytes = Vec::new();
    if path.symlink_metadata().is_ok_and(|meta| meta.is_file())
        && let Ok(file) = crate::changes::open_nonblocking(path)
    {
        // What was read before an error is still its first bytes.
        let _ = file.take(HEAD as u64).read_to_end(&mut bytes);
    }
    bytes
}

/// The first bytes of each of `blobs`, of the side `base`, with the number it is given with:
/// from two runs of git's for all of them, the first for their sizes. One that is missing, or
/// past [`HEADS`], is left out; one gone between the two is an error.
fn heads(base: &Base, blobs: &[(usize, &str)]) -> io::Result<Vec<(usize, Vec<u8>)>> {
    let mut sized = sizes(base, blobs)?;
    sized.sort_unstable();
    let mut left = HEADS;
    sized.retain(|(size, ..)| match left.checked_sub(*size as u64) {
        Some(rest) => {
            left = rest;
            true
        }
        None => false,
    });
    contents(base, &sized, HEAD)
}

/// A blob of the side compared with: its size, the number it is given with and its id.
pub(crate) type Sized<'a> = (usize, usize, &'a str);

/// Runs `git cat-file <option>` for `ids`, of the side `base`, what it says of them being `most`
/// bytes.
fn cat(base: &Base, option: &str, ids: Vec<&str>, most: u64) -> io::Result<Vec<u8>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let most = most + LINE * ids.len() as u64;
    let input = ids.join("\n") + "\n";
    let args = ["cat-file", option];
    run((base.git)()?, &args, input.as_bytes(), most, TIME_LIMIT)
}

/// The size of each of `blobs`, of the side `base`, but those that are missing.
pub(crate) fn sizes<'a>(base: &Base, blobs: &[(usize, &'a str)]) -> io::Result<Vec<Sized<'a>>> {
    let ids = blobs.iter().map(|(_, id)| *id).collect();
    let sizes = cat(base, "--batch-check=%(objectsize)", ids, 0)?;
    let sizes = String::from_utf8_lossy(&sizes);
    let sized = sizes.lines().zip(blobs);
    let sized = sized.filter_map(|(size, (i, id))| Some((size.parse().ok()?, *i, *id)));
    Ok(sized.collect())
}

/// What each of the blobs `sized` ([`sizes`]) holds, its first `keep` bytes, with its number.
pub(crate) fn contents(
    base: &Base,
    sized: &[Sized<'_>],
    keep: usize,
) -> io::Result<Vec<(usize, Vec<u8>)>> {
    let ids = sized.iter().map(|(.., id)| *id).collect();
    let most = sized.iter().map(|(size, ..)| *size as u64).sum();
    let out = cat(base, "--batch=%(objectsize)", ids, most)?;
    let mut rest = &out[..];
    let read = sized.iter().map(|(size, i, _)| {
        // Its size on a line, its bytes, and a line's end.
        let line = format!("{size}\n");
        let body = rest.strip_prefix(line.as_bytes());
        let (bytes, after) = body
            .and_then(|body| body.split_at_checked(*size))
            .ok_or_else(|| io::Error::other("git cat-file printed another object"))?;
        rest = after.strip_prefix(b"\n").unwrap_or(after);
        Ok((*i, bytes[..bytes.len().min(keep)].to_vec()))
    });
    read.collect()
}

/// The `linguist-generated` attribute of each of `paths`, from one run of `git` for all of
/// them: in the tree `source`, else in git's worktree. A path without it is left out. The
/// person's and the system's attributes are not the repository's word: they are not read.
fn attributes<'p>(
    mut git: Command,
    source: Option<&str>,
    paths: impl Iterator<Item = &'p [u8]>,
) -> io::Result<HashMap<Vec<u8>, bool>> {
    let mut input = Vec::new();
    for path in paths {
        input.extend_from_slice(path);
        input.push(0);
    }
    if input.is_empty() {
        return Ok(HashMap::new());
    }
    git.args(["-c", "core.attributesFile="])
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env_remove("GIT_ATTR_SOURCE");
    let source = source.map(|tree| format!("--source={tree}"));
    let mut args = vec!["check-attr", "-z", "--stdin"];
    args.extend(source.as_deref());
    args.push("linguist-generated");
    run(git, &args, &input, ATTRIBUTES, ATTRIBUTES_LIMIT).map(|out| parse_attributes(&out))
}

/// Parses `git check-attr -z`: path, attribute, value; `-linguist-generated` is false, a value
/// that is not a yes or a no nothing.
fn parse_attributes(out: &[u8]) -> HashMap<Vec<u8>, bool> {
    let fields: Vec<&[u8]> = out.split(|&b| b == 0).collect();
    let set = |value: &[u8]| match value {
        b"set" | b"true" => Some(true),
        b"unset" | b"false" => Some(false),
        _ => None,
    };
    let (records, _) = fields.as_chunks::<3>();
    records
        .iter()
        .filter_map(|[path, _, value]| Some((path.to_vec(), set(value)?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use FileClass::{Code, Docs, Generated, Renamed, Tests};

    /// The class of `path`, with nothing else known of it.
    fn named(path: &str) -> FileClass {
        of(path, None, None)
    }

    #[test]
    fn a_name_tells_its_class() {
        let code = [
            "src/main.rs",
            "src/test.rs",
            "crates/hive/src/testing.rs",
            "src/latest.ts",
            "src/contest.py",
            "src/attest.go",
            "src/ABTest.swift",
            "src/Test.tsx",
            "src/protest_march.py",
            "app/specs/loader.rb",
            "spec/openapi.ts",
            "Makefile",
            "Dockerfile",
            "CMakeLists.txt",
            "src/shop.css",
            "index.html",
            "assets/logo.png",
            "vite.config.ts",
            "src/lock.rs",
            "src/generated.rs",
            "src/map.js",
            "src/snap",
            "a",
            "",
            "/",
        ];
        let tests = [
            "crates/hive/tests/integration/main.rs",
            "crates/hive/src/mentions/tests.rs",
            "src/parse_test.rs",
            "src/parse_tests.rs",
            "src/a.test.ts",
            "src/a.test.tsx",
            "src/a.spec.js",
            "src/a.e2e.mts",
            "src/a.cy.jsx",
            "src/a.test-d.ts",
            "e2e/seen.ts",
            "src/__tests__/a.js",
            "src/__mocks__/fs.js",
            "src/__snapshots__/a.js.snap",
            "src/a.snap",
            "pkg/server_test.go",
            "pkg/testdata/in.json",
            "app/test_views.py",
            "app/views_test.py",
            "app/conftest.py",
            "tests/README.md",
            "Tests/HiveTests/Parser.swift",
            "App/ParserTests.swift",
            "app/src/test/java/shop/Orders.java",
            "app/OrdersTest.java",
            "app/OrdersTests.kt",
            "Orders/OrdersTests.cs",
            "app/OrdersTest.php",
            "app/OrdersSpec.scala",
            "spec/order_spec.rb",
            "lib/order_test.dart",
            "lib/order_test.exs",
            "base/strings_unittest.cc",
        ];
        let docs = [
            "README.md",
            "README",
            "docs/api.MD",
            "docs/guide.rst",
            "LICENSE",
            "CHANGELOG.txt",
            ".github/CODEOWNERS",
            ".github/workflows/ci.yml",
            ".gitignore",
            ".env.example",
            "src/.eslintrc.js",
            "Cargo.toml",
            "package.json",
            "tsconfig.json",
            "go.mod",
            "gradle.properties",
            "setup.cfg",
            "Info.plist",
        ];
        let generated = [
            "Cargo.lock",
            "fuzz/Cargo.lock",
            "package-lock.json",
            "web/pnpm-lock.yaml",
            "bun.lock",
            "yarn.lock",
            "poetry.lock",
            "go.sum",
            "Package.resolved",
            ".terraform.lock.hcl",
            "dist/app.min.js",
            "dist/app.js.map",
            "api/orders.pb.go",
            "api/orders_pb2.py",
            "lib/order.g.dart",
            // Written by a tool wherever it is.
            "tests/fixtures/Cargo.lock",
        ];
        for (class, paths) in [
            (Code, &code[..]),
            (Tests, &tests),
            (Docs, &docs),
            (Generated, &generated),
        ] {
            for path in paths {
                assert_eq!(named(path), class, "{path}");
            }
        }
    }

    #[test]
    fn a_tools_header_is_told() {
        for head in [
            "// Code generated by protoc-gen-go. DO NOT EDIT.\npackage a",
            "// Code generated by \"stringer -type=Pill\"; DO NOT EDIT.\n",
            "// @generated by prost-build\n",
            "// @generated from orders.proto\n",
            "// @generated: do not edit\n",
            "# This file is automatically @generated by x. Do not edit.\n",
            "# THIS FILE IS AUTOMATICALLY GENERATED BY X, DO NOT EDIT\n",
            "/**\n * @generated SignedSource<<0123>>\n */",
            "/* @generated */",
            "/** @generated */",
            "/*\nGenerated by the build. Do not edit.\n*/\n",
            "/* automatically generated by rust-bindgen 0.69.4 */",
            "//! This file is generated by build.rs. Do not edit.",
            "# Generated by the protocol buffer compiler.  DO NOT EDIT!\n",
            "//------\n// <auto-generated>\n//     This code was generated by a tool.\n",
            "#!/bin/sh\n# This file was generated by configure.\n# Do not edit!\n",
            "/* eslint-disable */\n// This file is auto-generated.\n// Do not edit by hand\n",
            "-- Autogenerated file, do not modify\n",
            "\"\"\"This file is generated from orders.proto, do not modify it.\"\"\"",
            "// GENERATED CODE - DO NOT MODIFY BY HAND\r\n",
            "\u{feff}// This file was autogenerated using a tool; don't edit\n",
            "// This file is generated, do not edit it.\n",
            // After the licence, and a build line.
            "/*\n * Copyright\n */\n\n//go:build !x\n\n// Code generated by k8s. DO NOT EDIT.\n",
            "/**/\n// @generated\n",
            "<?php\n// @generated\n",
        ] {
            assert!(says_generated(head.as_bytes(), false), "{head}");
        }
        for head in [
            "<!-- This file is generated by mdbook. Do not edit. -->",
            "<?xml version=\"1.0\"?>\n<!--\n  @generated\n-->\n",
            "<!DOCTYPE html>\n<!-- @generated -->\n",
        ] {
            assert!(says_generated(head.as_bytes(), true), "{head}");
        }
    }

    #[test]
    fn a_header_in_doubt_is_a_persons() {
        for head in [
            "",
            "// Reads the `@generated` header.\n",
            "// `@generated` is a mark.\n",
            "// @generated`\n",
            "// Files with a `// @generated` line.\n",
            "// Files marked @generated are skipped by this linter\n",
            "// @generated files are skipped by this linter\n",
            "// @generated files: do not edit\n",
            "// @generated, do not edit these\n",
            "// The @generatedness of a file.\n",
            "// @generatedness\n",
            "const MARK: &str = \"@generated\";\n",
            "let a = 1; // Code generated by x. DO NOT EDIT.\n",
            "// Names generated by the parser.\n",
            "// Ids generated by the server: do not modify them here\n",
            "// Generated by the server: do not modify them here\n",
            "// Generated by the server.\n",
            "// Automatically generated by create-app 1.2\n",
            // Files a tool starts and a person goes on with.
            "/*\n * This file was generated by the Gradle 'init' task.\n *\n * This is a build.\n */",
            "# This file was generated by the `rspec --init` command. Conventionally, all\n",
            "// This file was generated by create-app. Edit it as you like.\n",
            "// This file was generated with x\n// Do not edit these ids\n",
            "// This file was generated with x\n// Edit it.\n// Do not edit\n",
            "// This file is generated by hand, do not edit the ids\n",
            "// Do not edit\n",
            "// Generated files: do not edit\n",
            "// Automatically generated by the parser\n",
            "// Do not edit the order of these.\n",
            "// Finds what this file was generated from.\n",
            "// This file is not generated.\n",
            "// This file is generated when the tests run\n",
            "// This file is generatedness, do not edit\n",
            "// <auto-generated> marks a file as a tool's\n",
            // A generator's own template, below its first line of code.
            "// Writes the client.\nconst HEADER: &str = \"\n// Code generated by x. DO NOT EDIT.\n",
            "/* Writes it. */\nfn a() {}\n// @generated\n",
            "\"\"\"Writes it.\"\"\"\nHEADER = 1\n# @generated\n",
            "<!-- @generated -->",
            "// @generated\n\0",
        ] {
            assert!(!says_generated(head.as_bytes(), false), "{head}");
        }
        // A heading of a document is no comment.
        let heading = b"# @generated\n* @generated\n";
        assert!(!says_generated(heading, true));
        assert!(says_generated(heading, false));
        // A line cut where the reading stops may go on: "@generated files are skipped".
        let mut cut = vec![b'\n'; HEAD - 13];
        cut.extend(b"// @generated");
        assert_eq!(cut.len(), HEAD);
        assert!(!says_generated(&cut, false));
        assert!(says_generated(&cut[1..], false));
        // Nothing of the cut line is read, and all of the last whole one is.
        for len in [HEAD, HEAD + 1] {
            let ending = |end: &str| {
                let mut head = vec![b'\n'; len - end.len()];
                head.extend(end.bytes());
                head
            };
            assert!(!says_generated(&ending("\n// @generated by tool"), false));
            assert!(says_generated(&ending("// @generated by tool\n//"), false));
        }
    }

    #[test]
    fn it_warns_once_without_a_path() {
        let said = Once::new();
        crate::json_store::warnings();
        warn(&said);
        warn(&said);
        let line = "git cannot tell which changed files are generated: going by their names";
        assert_eq!(crate::json_store::warnings(), [line]);
    }

    #[test]
    fn the_marks_win_over_the_name_but_on_a_move() {
        assert_eq!(of("src/a.rs", None, Some(true)), Generated);
        assert_eq!(of("README.md", None, Some(true)), Generated);
        assert_eq!(of("tests/a.rs", None, Some(false)), Tests);
        // `-linguist-generated` on a lockfile.
        assert_eq!(of("Cargo.lock", None, Some(false)), Code);
        assert_eq!(of("a/Cargo.lock", Some("Cargo.lock"), Some(true)), Renamed);
        // The rules are never folded, by themselves or by a move.
        assert_eq!(of(".gitattributes", None, Some(true)), Docs);
        assert_eq!(of("a/.gitattributes", None, Some(true)), Docs);
        assert_eq!(of("a/x.gitattributes", None, Some(true)), Generated);
        assert_eq!(of("a/.gitattributes", Some(".gitattributes"), None), Docs);
    }

    #[test]
    fn a_move_that_changes_what_a_file_is_is_not_folded() {
        assert_eq!(of("src/b.rs", Some("src/a.rs"), None), Renamed);
        assert_eq!(of("docs/b.md", Some("a.txt"), None), Renamed);
        // Out of the documents into what runs, or the other way.
        assert_eq!(of("src/run", Some("docs/run.txt"), None), Code);
        assert_eq!(of("tests/a.rs", Some("src/a.rs"), None), Tests);
        assert_eq!(of("src/a.rs", Some("tests/a.rs"), None), Code);
        // Where tools look for what to run.
        let workflow = ".github/workflows/x.yml";
        assert_eq!(of(workflow, Some("docs/x.txt"), None), Docs);
        assert_eq!(of(".envrc", Some(".env.example"), None), Docs);
        assert_eq!(of("a/.husky/b", Some("a/b"), None), Code);
        assert_eq!(of("docs/x.txt", Some(workflow), None), Renamed);
    }

    #[test]
    fn attributes_are_parsed() {
        let out = b"a\0linguist-generated\0set\0b\nc\0linguist-generated\0unset\0\
d\0linguist-generated\0unspecified\0e\0linguist-generated\0true\0\
f\0linguist-generated\0false\0g\0linguist-generated\0maybe\0h\0linguist-generated\0";
        let want = [("a", true), ("b\nc", false), ("e", true), ("f", false)];
        let want = want.map(|(path, set)| (path.as_bytes().to_vec(), set));
        assert_eq!(parse_attributes(out), HashMap::from(want));
        assert_eq!(parse_attributes(b""), HashMap::new());
    }

    use crate::health::tests::run as git;

    /// A repository with one commit of `files`, and what each path of it was there.
    struct Repo {
        dir: tempfile::TempDir,
    }

    impl Repo {
        fn new(files: &[(&str, &str)]) -> Self {
            let dir = tempfile::tempdir().unwrap();
            git(dir.path(), &["init", "-q", "-b", "main"]);
            let repo = Self { dir };
            for (path, text) in files {
                repo.write(path, text);
            }
            git(repo.path(), &["add", "-A"]);
            git(repo.path(), &["commit", "-q", "-m", "first"]);
            repo
        }

        fn path(&self) -> &Path {
            self.dir.path()
        }

        fn write(&self, path: &str, text: &str) {
            let path = self.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        /// What `path` was in the commit, its content's id asked of git.
        fn was(&self, path: &str) -> Was {
            let spec = format!("HEAD:{path}");
            let id = git::output(self.path(), &["rev-parse", &spec], &[0]).unwrap();
            Was {
                path: path.into(),
                blob: Some(String::from_utf8(id).unwrap().trim().to_owned()),
                moved: false,
            }
        }

        /// The class of each of `paths`: one ending in `?` was not in the commit.
        fn classes(&self, paths: &[&str]) -> Vec<FileClass> {
            self.classes_in("HEAD", self.path(), paths)
        }

        fn classes_in(&self, tree: &str, dir: &Path, paths: &[&str]) -> Vec<FileClass> {
            let was: Vec<_> = paths
                .iter()
                .map(|path| (!path.ends_with('?')).then(|| self.was(path)))
                .collect();
            let files: Vec<(&[u8], Option<&Was>)> = paths
                .iter()
                .zip(&was)
                .map(|(path, was)| (path.trim_end_matches('?').as_bytes(), was.as_ref()))
                .collect();
            let git = || git::background(self.path());
            let base = Base {
                dir,
                tree,
                git: &git,
            };
            classes(&base, &files)
        }
    }

    const MARKED: &str = "// @generated\n";

    #[test]
    fn a_mark_the_base_had_folds_and_one_the_change_adds_does_not() {
        let repo = Repo::new(&[
            (".gitattributes", "gen/** linguist-generated\n"),
            ("gen/a.rs", "a\n"),
            ("src/a.rs", "a\n"),
            ("src/b.rs", "b\n"),
            ("src/schema.rs", MARKED),
        ]);
        let paths = ["gen/a.rs", "src/schema.rs", "src/a.rs", "src/b.rs"];
        assert_eq!(repo.classes(&paths), [Generated, Generated, Code, Code]);
        // The change marks two more files, and its own rule.
        repo.write("src/b.rs", MARKED);
        let more = "gen/** linguist-generated\nsrc/a.rs linguist-generated\n\
                    .gitattributes linguist-generated\n";
        repo.write(".gitattributes", more);
        assert_eq!(repo.classes(&paths), [Generated, Generated, Code, Code]);
        assert_eq!(repo.classes(&[".gitattributes"]), [Docs]);
        // New files: no mark of theirs was there, only a known name tells.
        repo.write("src/new.rs", MARKED);
        let new = ["gen/new.rs?", "src/new.rs?", "gen/Cargo.lock?"];
        assert_eq!(repo.classes(&new), [Code, Code, Generated]);
        // The rules committed do not fold themselves later either.
        git(repo.path(), &["commit", "-qam", "second"]);
        let later = [".gitattributes", "src/a.rs", "src/b.rs"];
        assert_eq!(repo.classes(&later), [Docs, Generated, Generated]);
    }

    /// A file a person took over from a tool is read, whichever mark told it was the tool's.
    #[test]
    fn a_mark_the_change_removes_folds_nothing() {
        let repo = Repo::new(&[
            (
                ".gitattributes",
                "a.rs linguist-generated\nboth.rs linguist-generated\n\
                 mine.rs -linguist-generated\n",
            ),
            ("a.rs", "a\n"),
            ("both.rs", MARKED),
            ("mine.rs", MARKED),
            ("b.rs", MARKED),
            ("c.rs", MARKED),
            ("d.md", "<!-- @generated -->\n"),
            ("gone.rs", MARKED),
        ]);
        let marked = ["a.rs", "both.rs", "b.rs", "c.rs", "d.md"];
        assert_eq!(repo.classes(&marked), [Generated; 5]);
        assert_eq!(repo.classes(&["mine.rs"]), [Code]);
        repo.write("b.rs", "fn mine() {}\n");
        repo.write("c.rs", "// @generated\nfn a() {}\n");
        repo.write("d.md", "# @generated\n");
        std::fs::remove_file(repo.path().join("gone.rs")).unwrap();
        // The rules go: a header the base said nothing of is no reason to believe it now.
        repo.write(".gitattributes", "");
        let now = [Code, Code, Code, Generated, Docs];
        assert_eq!(repo.classes(&marked), now);
        assert_eq!(repo.classes(&["mine.rs", "gone.rs"]), [Code, Code]);
    }

    #[test]
    fn a_renamed_files_marks_are_those_of_its_old_path() {
        let repo = Repo::new(&[
            (".gitattributes", "gen/** linguist-generated\n"),
            ("gen/a.rs", "a\n"),
            ("src/a.rs", MARKED),
            ("src/b.rs", "b\n"),
        ]);
        let git = || git::background(repo.path());
        let base = Base {
            dir: repo.path(),
            tree: "HEAD",
            git: &git,
        };
        let from = |old: &str, new: &'static str| (new.as_bytes(), repo.was(old));
        let files = [
            from("gen/a.rs", "gen/b.rs"),
            // Out of the tool's folder, and into it.
            from("gen/a.rs", "src/c.rs"),
            from("src/b.rs", "gen/c.rs"),
            from("src/a.rs", "src/d.rs"),
        ];
        repo.write("src/d.rs", "// @generated\nmore\n");
        let files: Vec<_> = files.iter().map(|(new, was)| (*new, Some(was))).collect();
        assert_eq!(classes(&base, &files), [Generated, Code, Code, Generated]);
    }

    #[test]
    fn a_persons_mark_counts_on_either_side() {
        let repo = Repo::new(&[
            (
                ".gitattributes",
                "gen/** linguist-generated\ngen/mine.rs -linguist-generated\n\
                 a/Cargo.lock linguist-generated=false\nsrc/mine.rs -linguist-generated\n",
            ),
            ("gen/mine.rs", MARKED),
            ("gen/a.rs", "a\n"),
            ("src/mine.rs", MARKED),
            ("src/a.rs", MARKED),
            ("a/Cargo.lock", "a\n"),
            ("b/Cargo.lock", "a\n"),
        ]);
        let paths = [
            "gen/mine.rs",
            "src/mine.rs",
            "a/Cargo.lock",
            "gen/a.rs",
            "src/a.rs",
            "b/Cargo.lock",
        ];
        let before = [Code, Code, Code, Generated, Generated, Generated];
        assert_eq!(repo.classes(&paths), before);
        assert_eq!(repo.classes(&["a/Cargo.lock?"]), [Code]);
        // The change takes the others back, one of them by dropping its rule.
        let rules = "*.rs -linguist-generated\ngen/a.rs !linguist-generated\n\
                     b/Cargo.lock -linguist-generated\n";
        repo.write(".gitattributes", rules);
        assert_eq!(repo.classes(&paths[3..]), [Code, Code, Code]);
        assert_eq!(repo.classes(&["b/Cargo.lock?"]), [Code]);
    }

    /// Attributes no diff shows fold nothing: the repository's `info/attributes`, and a file
    /// its configuration names.
    #[test]
    fn attributes_of_this_machine_alone_fold_nothing() {
        let repo = Repo::new(&[
            (".gitattributes", "gen/** linguist-generated\n"),
            ("gen/a.rs", "a\n"),
            ("src/a.rs", "a\n"),
            ("src/b.rs", MARKED),
        ]);
        let paths = ["gen/a.rs", "src/a.rs", "src/b.rs"];
        let mine = repo.path().join(".git/mine");
        std::fs::write(&mine, "src/a.rs linguist-generated\n").unwrap();
        let mine = mine.to_str().unwrap();
        git(repo.path(), &["config", "core.attributesFile", mine]);
        assert_eq!(repo.classes(&paths), [Generated, Code, Generated]);
        // Git does not tell which of the two said it: none is believed.
        repo.write(".git/info/attributes", "src/a.rs linguist-generated\n");
        assert_eq!(repo.classes(&paths), [Code, Code, Generated]);
        repo.write(".git/info/attributes", "src/b.rs -linguist-generated\n");
        assert_eq!(repo.classes(&paths), [Code, Code, Code]);
    }

    /// A git without `--source`, or that fails, leaves the names; so does the worktree's side.
    #[test]
    fn what_git_cannot_tell_leaves_the_names() {
        let repo = Repo::new(&[
            (".gitattributes", "gen/** linguist-generated\n"),
            ("gen/a.rs", "a\n"),
            ("src/a.rs", MARKED),
            ("Cargo.lock", "a\n"),
        ]);
        let paths = ["gen/a.rs", "src/a.rs", "Cargo.lock"];
        let names = [Code, Code, Generated];
        assert_eq!(repo.classes(&paths), [Generated; 3]);
        assert_eq!(repo.classes_in("nope", repo.path(), &paths), names);
        let outside = tempfile::tempdir().unwrap();
        assert_eq!(repo.classes_in("HEAD", outside.path(), &paths), names);
        // Nothing to ask: git is not run, so a folder outside git is no error.
        let command = || git::background(outside.path()).unwrap();
        let none = attributes(command(), None, std::iter::empty()).unwrap();
        assert_eq!(none, HashMap::new());
        assert!(attributes(command(), None, [&b"a"[..]].into_iter()).is_err());
    }

    #[test]
    fn attributes_are_asked_for_any_name() {
        let odd = "gen/a\nb \"c\".rs";
        let repo = Repo::new(&[(
            ".gitattributes",
            "gen/** linguist-generated\n*.x linguist-generated=true\n\
             *.y linguist-generated=false\n*.z linguist-generated=maybe\n",
        )]);
        let paths = [odd, "a.x", "a.y", "a.z", "src/a.rs", "-z"];
        for source in [None, Some("HEAD")] {
            let git = git::background(repo.path()).unwrap();
            let asked = paths.iter().map(|p| p.as_bytes());
            let found = attributes(git, source, asked).unwrap();
            let want = [(odd, true), ("a.x", true), ("a.y", false)];
            let want = want.map(|(path, set)| (path.as_bytes().to_vec(), set));
            assert_eq!(found, HashMap::from(want));
        }
    }

    /// The worktree's own attributes are read in it alone, and from files alone.
    #[cfg(unix)]
    #[test]
    fn no_attributes_are_read_through_a_link_or_from_a_fifo() {
        let repo = Repo::new(&[
            ("d/Cargo.lock", "a\n"),
            ("e/f/Cargo.lock", "a\n"),
            ("e/a.rs", MARKED),
        ]);
        let paths = ["d/Cargo.lock", "e/f/Cargo.lock"];
        let outside = tempfile::tempdir().unwrap();
        let rules = "* -linguist-generated\n";
        std::fs::write(outside.path().join(".gitattributes"), rules).unwrap();
        repo.write("d/.gitattributes", rules);
        assert_eq!(repo.classes(&paths), [Code, Generated]);
        std::fs::remove_dir_all(repo.path().join("d")).unwrap();
        std::os::unix::fs::symlink(outside.path(), repo.path().join("d")).unwrap();
        assert!(!readable(repo.path(), b"d/Cargo.lock"));
        assert!(readable(repo.path(), b"e/f/Cargo.lock"));
        assert!(readable(repo.path(), b"d"));
        assert_eq!(repo.classes(&paths), [Generated, Generated]);
        // Through a link to the worktree itself it is still the worktree.
        let link = outside.path().join("link");
        std::os::unix::fs::symlink(repo.path(), &link).unwrap();
        assert!(readable(&link, b"e/f/Cargo.lock"));
        // A FIFO would never answer: git is not asked, so nothing waits for its limit.
        let fifo = repo.path().join("e/.gitattributes");
        nix::unistd::mkfifo(&fifo, nix::sys::stat::Mode::S_IRWXU).unwrap();
        assert!(!readable(repo.path(), b"e/f/Cargo.lock"));
        let asked = std::time::Instant::now();
        assert_eq!(repo.classes(&paths), [Generated, Generated]);
        // Whether a person took the file back cannot be asked: its header is not believed.
        assert_eq!(repo.classes(&["e/a.rs"]), [Code]);
        assert!(asked.elapsed() < ATTRIBUTES_LIMIT);
    }

    #[test]
    fn only_the_first_bytes_of_a_regular_file_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a");
        std::fs::write(&file, vec![b'x'; HEAD + 1]).unwrap();
        assert_eq!(head(&file), vec![b'x'; HEAD]);
        std::fs::write(&file, "short").unwrap();
        assert_eq!(head(&file), b"short");
        assert_eq!(head(&dir.path().join("missing")), b"");
        assert_eq!(head(dir.path()), b"");
        // A link is its target's name, not the target; a FIFO would never answer.
        #[cfg(unix)]
        {
            let link = dir.path().join("link");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            assert_eq!(head(&link), b"");
            let fifo = dir.path().join("fifo");
            nix::unistd::mkfifo(&fifo, nix::sys::stat::Mode::S_IRWXU).unwrap();
            assert_eq!(head(&fifo), b"");
        }
    }

    /// A header is read in the worktree alone: not where a folder of it was made a link to.
    #[cfg(unix)]
    #[test]
    fn no_header_is_read_through_a_linked_folder() {
        let repo = Repo::new(&[("d/a.rs", MARKED)]);
        assert_eq!(repo.classes(&["d/a.rs"]), [Generated]);
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("a.rs"), MARKED).unwrap();
        std::fs::remove_dir_all(repo.path().join("d")).unwrap();
        std::os::unix::fs::symlink(outside.path(), repo.path().join("d")).unwrap();
        assert_eq!(repo.classes(&["d/a.rs"]), [Code]);
    }

    /// A blob gone between the two runs gives no other file's bytes: nothing is believed.
    #[test]
    fn a_blob_gone_meanwhile_is_an_error() {
        let repo = Repo::new(&[("a.rs", "a\n"), ("b.rs", MARKED)]);
        let id = |path: &str| repo.was(path).blob.unwrap();
        let (a, b) = (id("a.rs"), id("b.rs"));
        let runs = std::cell::Cell::new(0);
        let git = || {
            runs.set(runs.get() + 1);
            if runs.get() == 2 {
                let (folder, name) = a.split_at(2);
                let object = repo.path().join(".git/objects").join(folder).join(name);
                std::fs::remove_file(object).unwrap();
            }
            git::background(repo.path())
        };
        let base = Base {
            dir: repo.path(),
            tree: "HEAD",
            git: &git,
        };
        let error = heads(&base, &[(0, &a), (1, &b)]).unwrap_err();
        assert_eq!(error.to_string(), "git cat-file printed another object");
        assert_eq!(runs.get(), 2);
    }

    #[test]
    fn heads_are_the_first_bytes_of_what_fits() {
        let long = "x".repeat(HEAD + 1);
        let repo = Repo::new(&[("a", ""), ("b", "b\n\nb"), ("c", &long)]);
        let git = || git::background(repo.path());
        let base = Base {
            dir: repo.path(),
            tree: "HEAD",
            git: &git,
        };
        let id = |path: &str| repo.was(path).blob.unwrap();
        let (a, b, c) = (id("a"), id("b"), id("c"));
        let missing = "1".repeat(a.len());
        let blobs = [(7, &c[..]), (1, &missing), (3, &b), (4, &a), (5, &b)];
        let want = [
            (4, Vec::new()),
            (3, b"b\n\nb".to_vec()),
            (5, b"b\n\nb".to_vec()),
            (7, vec![b'x'; HEAD]),
        ];
        assert_eq!(heads(&base, &blobs).unwrap(), want);
        assert_eq!(heads(&base, &[]).unwrap(), []);
        assert_eq!(heads(&base, &[(0, &missing[..]); 6]).unwrap(), []);
        // Past the budget the largest go, whatever their place.
        let big = "y".repeat(HEADS as usize - 4);
        repo.write("big", &big);
        git::output(repo.path(), &["add", "big"], &[0]).unwrap();
        let spec = ["rev-parse", ":big"];
        let out = git::output(repo.path(), &spec, &[0]).unwrap();
        let big = String::from_utf8(out).unwrap();
        let kept = |blobs: &[(usize, &str)]| -> Vec<usize> {
            let heads = heads(&base, blobs).unwrap();
            heads.into_iter().map(|(i, _)| i).collect()
        };
        assert_eq!(kept(&[(0, big.trim()), (1, &b)]), [1, 0]);
        assert_eq!(kept(&[(0, big.trim()), (1, &b), (2, &b)]), [1, 2]);
    }

    /// A small deterministic generator (no `proptest` in the workspace), as `mentions`'.
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % n as u64) as usize
        }

        fn text(&mut self, pieces: &[&str]) -> String {
            let n = self.below(8);
            (0..n).map(|_| pieces[self.below(pieces.len())]).collect()
        }
    }

    #[test]
    fn any_name_and_any_bytes_have_a_class_the_rules_hold_for() {
        let names = [
            "/",
            ".",
            "..",
            "test",
            "tests",
            "_test",
            ".rs",
            ".md",
            ".lock",
            "Cargo",
            "é",
            "\n",
            "@generated",
            " ",
            ".min.js",
            "\u{202e}",
        ];
        let texts = [
            "// ",
            "@generated",
            "\n",
            "\0",
            "do not edit",
            "generated by ",
            "é",
            "*",
            "<!--",
            "`",
        ];
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        for _ in 0..3000 {
            let (path, text) = (rng.text(&names), rng.text(&texts));
            let marked = of(&path, None, Some(true));
            let rules = path.rsplit('/').next() == Some(".gitattributes");
            assert_eq!(marked == Generated, !rules, "{path:?}");
            assert!(!of(&path, None, Some(false)).is_noise(), "{path:?}");
            // A move folds only what is the same under both names, out of any hidden folder.
            let class = of(&path, Some("src/a.rs"), None);
            let hidden = path.starts_with('.') || path.contains("/.");
            let same = named(&path) == Code && !hidden;
            assert_eq!(class == Renamed, same, "{path:?}");
            // Whatever a file holds, code before its first comment ends the search.
            assert!(
                !says_generated(format!("x\n{text}").as_bytes(), false),
                "{text:?}"
            );
            // A deeper folder of no meaning changes nothing.
            assert_eq!(named(&format!("src/{path}")), named(&path), "{path:?}");
        }
    }
}

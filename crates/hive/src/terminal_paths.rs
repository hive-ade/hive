//! The files a terminal's output names (36.19): each text the app found under the mouse is a
//! path, perhaps with a position (`src/a.ts:42:7`), read from the terminal's current folder,
//! then from its worktree's root. What a terminal prints is untrusted, so only a regular file
//! inside the worktree, not in its `.git`, is one: a path that leaves the worktree by its text
//! is never looked up on disk, one that leaves it through a link is refused by the open every
//! file read uses ([`file::open_outside_git`]), and each is answered as a missing file is.

use std::path::{Path, PathBuf};

use hive_protocol::{PATHS_LIMIT, TerminalPath};

use crate::file;
use crate::instructions::lexical;
use crate::paths::canonical;

/// The file of the worktree at `worktree` each of `texts` names (the first [`PATHS_LIMIT`]), in
/// their order, for a terminal whose shell is in `cwd`. `may` says whether the asker may read a
/// path of the worktree.
pub fn find(
    worktree: &Path,
    cwd: Option<&Path>,
    texts: &[String],
    may: &dyn Fn(&str) -> bool,
) -> Vec<Option<TerminalPath>> {
    let texts = texts.iter().take(PATHS_LIMIT);
    let Ok(root) = canonical(worktree) else {
        return texts.map(|_| None).collect();
    };
    let cwd = cwd.and_then(|cwd| canonical(cwd).ok());
    let from: Vec<&PathBuf> = cwd.iter().chain([&root]).collect();
    texts
        .map(|text| {
            let (named, line) = position(text);
            let mut paths = from.iter().filter_map(|from| inside(&root, from, named));
            let path = paths.find(|path| may(path) && is_file(&root, path))?;
            Some(TerminalPath { path, line })
        })
        .collect()
}

/// `text` without the `:line` or `:line:col` it ends in, and that line (a line 0 is none).
fn position(text: &str) -> (&str, Option<u32>) {
    fn number(text: &str) -> Option<(&str, u32)> {
        let (rest, digits) = text.rsplit_once(':')?;
        // `parse` would take a sign.
        let plain = digits.bytes().all(|b| b.is_ascii_digit());
        Some((rest, digits.parse().ok().filter(|_| plain)?))
    }
    let Some((path, last)) = number(text) else {
        return (text, None);
    };
    let (path, line) = number(path).unwrap_or((path, last));
    (path, Some(line).filter(|line| *line > 0))
}

/// `named`, read from the folder `from`, as a path relative to `root`, by its text alone: `None`
/// outside `root`.
fn inside(root: &Path, from: &Path, named: &str) -> Option<String> {
    let full = lexical(&from.join(named));
    let path = full.strip_prefix(root).ok()?;
    path.to_str().map(str::to_owned)
}

/// Whether `path` is a regular file of the worktree at `root`, one Hive opens to read.
fn is_file(root: &Path, path: &str) -> bool {
    matches!(file::open_outside_git(root, path), Ok(Some(_)))
}

#[cfg(unix)]
#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    /// A worktree with files, beside a folder outside it: its root and the outside.
    fn tree() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let base = canonical(dir.path()).unwrap();
        let (root, outside) = (base.join("w"), base.join("out"));
        for folder in ["w/src/deep", "w/.git", "w/sub/.git", "out"] {
            std::fs::create_dir_all(base.join(folder)).unwrap();
        }
        for file in [
            "w/README.md",
            "w/src/a.ts",
            "w/src/README.md",
            "w/src/é 字.ts",
            "w/.git/config",
            "w/sub/.git/config",
            "out/secret",
            "w2",
        ] {
            std::fs::write(base.join(file), "x\n").unwrap();
        }
        (dir, root, outside)
    }

    /// The path and line `text` names in `root` for a shell in `cwd`.
    fn named(root: &Path, cwd: &Path, text: &str) -> Option<(String, Option<u32>)> {
        let found = find(root, Some(cwd), &[text.to_owned()], &|_| true);
        let [found] = <[_; 1]>::try_from(found).unwrap();
        found.map(|found| (found.path, found.line))
    }

    fn at(path: &str, line: impl Into<Option<u32>>) -> Option<(String, Option<u32>)> {
        Some((path.to_owned(), line.into()))
    }

    #[test]
    fn a_position_is_what_a_path_ends_in() {
        for (text, expected) in [
            ("src/a.ts", ("src/a.ts", None)),
            ("src/a.ts:42", ("src/a.ts", Some(42))),
            ("src/a.ts:42:7", ("src/a.ts", Some(42))),
            ("a:1:2:3", ("a:1", Some(2))),
            ("a.ts:0", ("a.ts", None)),
            ("a.ts:0:3", ("a.ts", None)),
            ("a.ts:1:0", ("a.ts", Some(1))),
            // Not a position: part of the name.
            ("a.ts:", ("a.ts:", None)),
            ("a.ts:+4", ("a.ts:+4", None)),
            ("a.ts:4x", ("a.ts:4x", None)),
            ("a.ts:4294967296", ("a.ts:4294967296", None)),
            ("a.ts:x:4", ("a.ts:x", Some(4))),
            ("", ("", None)),
            (":4", ("", Some(4))),
        ] {
            assert_eq!(position(text), expected, "{text:?}");
        }
    }

    #[test]
    fn a_text_names_a_file_from_the_shells_folder_then_from_the_root() {
        let (_dir, root, outside) = tree();
        let src = root.join("src");
        assert_eq!(named(&root, &root, "src/a.ts:42:7"), at("src/a.ts", 42));
        assert_eq!(named(&root, &src, "a.ts:42"), at("src/a.ts", 42));
        assert_eq!(named(&root, &src, "./deep/../a.ts"), at("src/a.ts", None));
        assert_eq!(named(&root, &src, "../README.md"), at("README.md", None));
        // The shell's folder first.
        assert_eq!(named(&root, &src, "README.md"), at("src/README.md", None));
        // As a tool run from the root prints it.
        assert_eq!(named(&root, &src, "src/a.ts:3"), at("src/a.ts", 3));
        // An absolute path in the worktree.
        let full = format!("{}:9", root.join("src/a.ts").display());
        assert_eq!(named(&root, &src, &full), at("src/a.ts", 9));
        assert_eq!(named(&root, &root, "src/é 字.ts:2"), at("src/é 字.ts", 2));
        // A shell outside the worktree, in a folder that is gone, or whose folder is unknown.
        assert_eq!(named(&root, &outside, "src/a.ts"), at("src/a.ts", None));
        let gone = root.join("gone");
        assert_eq!(named(&root, &gone, "src/a.ts"), at("src/a.ts", None));
        let unknown = find(&root, None, &["src/a.ts".into()], &|_| true);
        assert_eq!(unknown[0].as_ref().unwrap().path, "src/a.ts");
    }

    #[test]
    fn nothing_but_a_regular_file_inside_the_worktree_is_named() {
        let (_dir, root, outside) = tree();
        let secret = outside.join("secret").display().to_string();
        symlink(&outside, root.join("way-out")).unwrap();
        symlink(outside.join("secret"), root.join("leak")).unwrap();
        symlink(root.join(".git/config"), root.join("git-link")).unwrap();
        symlink("nowhere", root.join("dangling")).unwrap();
        nix::unistd::mkfifo(&root.join("fifo"), nix::sys::stat::Mode::S_IRWXU).unwrap();
        let long = "a/".repeat(4096);
        for text in [
            // Outside, there or not.
            "../out/secret",
            "../out/nope",
            "../w2",
            "../../../../../../../../../../etc/passwd",
            &secret,
            "/etc/passwd",
            "/nope",
            "src/../../out/secret",
            // Through a link.
            "way-out/secret",
            "way-out/nope",
            "leak",
            "leak:3",
            "dangling",
            // A folder, a FIFO (never waited for), what is not there, no path.
            "src",
            "src/",
            "fifo",
            "src/nope.ts:4",
            "src/a.ts/b",
            "",
            ".",
            "..",
            ":4",
            // The repository's own.
            ".git/config",
            ".GIT/config",
            "sub/.git/config",
            "git-link",
            // Hostile text.
            "src/a.ts\0",
            "src/a.ts\n",
            "\u{1b}]0;x\u{7}",
            "~/w/src/a.ts",
            "file:///etc/passwd",
            &long,
        ] {
            assert_eq!(named(&root, &root, text), None, "{text:?}");
        }
        // From a shell outside, no name there is told either.
        assert_eq!(named(&root, &outside, "secret"), None);
        assert_eq!(named(&root, &outside, "./secret"), None);
        // A link inside the worktree to a file inside it is that file, by the name printed.
        symlink("src/a.ts", root.join("inner")).unwrap();
        assert_eq!(named(&root, &root, "inner:5"), at("inner", 5));
        // A worktree that is gone.
        assert_eq!(named(&root.join("gone"), &root, "src/a.ts"), None);
    }

    #[test]
    fn texts_are_answered_in_order_up_to_the_limit_and_only_what_the_asker_may_read() {
        let (_dir, root, _) = tree();
        let texts = |n: usize| vec!["src/a.ts".to_owned(); n];
        let all = |_: &str| true;
        let count = |n: usize| find(&root, None, &texts(n), &all).len();
        assert_eq!(count(0), 0);
        assert_eq!(count(PATHS_LIMIT), PATHS_LIMIT);
        assert_eq!(count(PATHS_LIMIT + 1), PATHS_LIMIT);
        let mixed: Vec<String> = ["nope", "README.md:2", "src/a.ts"].map(Into::into).into();
        let paths = |found: Vec<Option<TerminalPath>>| -> Vec<Option<String>> {
            found.into_iter().map(|f| f.map(|f| f.path)).collect()
        };
        let (readme, a) = (Some("README.md".to_owned()), Some("src/a.ts".to_owned()));
        assert_eq!(
            paths(find(&root, None, &mixed, &all)),
            [None, readme.clone(), a]
        );
        let may = |path: &str| path != "src/a.ts";
        assert_eq!(paths(find(&root, None, &mixed, &may)), [None, readme, None]);
        // Refused in the shell's folder, it is still looked for from the root.
        let src = root.join("src");
        let may = |path: &str| path != "src/README.md";
        let found = find(&root, Some(&src), &["README.md".into()], &may);
        assert_eq!(paths(found), [Some("README.md".to_owned())]);
    }
}

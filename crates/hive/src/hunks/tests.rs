use std::fs;
use std::process::Command;

use super::*;

/// A small deterministic generator for the property tests (no `proptest` in the workspace), as
/// `mentions`'.
struct Rng(u64);

impl Rng {
    /// A number under `most`.
    fn next(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % most as u64) as usize
    }

    /// A text of a few short lines, many the same, some ended by `\r\n`, the last one ended or
    /// not.
    fn text(&mut self) -> Vec<u8> {
        let ended = ["a\n", "b\n", "\n", "a\r\n", "long line\n", "}\n"];
        let last = ["", "", "a", "b", "}"];
        let mut text = String::new();
        for _ in 0..self.next(12) {
            text.push_str(ended[self.next(ended.len())]);
        }
        text.push_str(last[self.next(last.len())]);
        text.into_bytes()
    }
}

/// Puts the changes from `from` to `to` in `from` one at a time, in any order, checking that the
/// lines around each stay as they are.
fn one_by_one(rng: &mut Rng, from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut text = from.to_vec();
    // Each one leaves at least one less, so there are never more than the lines of both.
    for _ in 0..lines(from).len() + lines(to).len() {
        let left = spans(&text, to);
        if left.is_empty() {
            break;
        }
        let span = &left[rng.next(left.len())];
        let next = replaced(&text, &span.old, to, &span.new);
        let (was, now) = (lines(&text), lines(&next));
        let after = was.len() - span.old.end;
        assert_eq!(was[..span.old.start], now[..span.old.start]);
        assert_eq!(was[span.old.end..], now[now.len() - after..]);
        text = next;
    }
    text
}

/// Texts whose changes are staged one at a time: `HEAD`'s and the disk's.
fn pairs() -> impl Iterator<Item = (Rng, Vec<u8>, Vec<u8>)> {
    (1..=2000).map(|seed| {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15_u64.wrapping_mul(seed));
        let (old, new) = (rng.text(), rng.text());
        (rng, old, new)
    })
}

#[test]
fn every_change_in_any_order_makes_the_other_text() {
    for (mut rng, old, new) in pairs() {
        assert_eq!(one_by_one(&mut rng, &old, &new), new);
        // Out again, in any order too.
        assert_eq!(one_by_one(&mut rng, &new, &old), old);
    }
}

#[test]
fn a_change_staged_then_unstaged_leaves_the_index_as_it_was() {
    for (mut rng, head, disk) in pairs() {
        for span in spans(&head, &disk) {
            let index = replaced(&head, &span.old, &disk, &span.new);
            assert_eq!(one_by_one(&mut rng, &index, &head), head);
        }
    }
}

/// `text` with every line ended by `\r\n`.
fn dos(text: &[u8]) -> Vec<u8> {
    let ended = String::from_utf8(unix(text)).unwrap();
    ended.replace('\n', "\r\n").into_bytes()
}

#[test]
fn every_change_discarded_in_any_order_leaves_the_index_s_text() {
    for (mut rng, index, disk) in pairs() {
        let (index, disk) = (unix(&index), unix(&disk));
        for ended in [unix, dos] {
            let mut raw = ended(&disk);
            // Whether the file showed all along how its lines end; one that does not gets the
            // index's own.
            let mut shown = true;
            for _ in 0..lines(&disk).len() + lines(&index).len() {
                // What git would store: the same, or with `\n` alone.
                let clean = unix(&raw);
                let left = spans(&index, &clean);
                if left.is_empty() {
                    break;
                }
                shown &= raw.contains(&b'\n');
                let span = &left[rng.next(left.len())];
                raw = undone(&raw, &clean, &index, span).unwrap();
            }
            assert_eq!(unix(&raw), index);
            assert!(!shown || raw == ended(&index), "{raw:?}");
        }
    }
}

#[test]
fn a_change_is_discarded_only_when_its_lines_ends_are_known() {
    let span = Span {
        old: 0..1,
        new: 0..1,
    };
    let undone = |raw: &[u8], index: &[u8]| undone(raw, &unix(raw), index, &span);
    assert_eq!(undone(b"A\r\nb\r\n", b"a\nb\n").unwrap(), b"a\r\nb\r\n");
    assert_eq!(undone(b"A\r\nb", b"a\nb").unwrap(), b"a\r\nb");
    assert_eq!(undone(b"A\nb\n", b"a\nb\n").unwrap(), b"a\nb\n");
    // Both ends in the file.
    assert_eq!(undone(b"A\r\nb\n", b"a\nb\n"), None);
    // The index's `\r\n` with none on disk: git may or may not store them so.
    assert_eq!(undone(b"A\nb\n", b"a\r\nb\n"), None);
    let line = |raw: &[u8]| super::undone(raw, raw, b"a\r\nb\n", &span);
    assert_eq!(line(b"A\nb\n"), None);
    assert_eq!(line(b"A\nb\r\n").unwrap(), b"a\r\nb\r\n");
    // Not in the lines that come back.
    assert_eq!(
        super::undone(b"A\nb\n", b"A\nb\n", b"a\nb\r\n", &span).unwrap(),
        b"a\nb\n"
    );
    // Git would not store the index's `\r\n` again.
    assert_eq!(undone(b"A\r\nb\r\n", b"a\r\nb\n"), None);
}

#[test]
fn a_line_is_found_on_the_other_side() {
    for (_, old, new) in pairs() {
        let spans = spans(&old, &new);
        for (at, line) in lines(&old).into_iter().enumerate() {
            let there = place(&spans, at);
            match spans.iter().find(|span| span.old.contains(&at)) {
                Some(span) => assert_eq!(there, span.new.start),
                None => assert_eq!(lines(&new)[there], line),
            }
        }
    }
}

#[test]
fn a_last_line_without_its_newline_is_another_line() {
    let span = |old: Range<usize>, new: Range<usize>| Span { old, new };
    assert_eq!(spans(b"a\nb", b"a\nb\n"), [span(1..2, 1..2)]);
    // The added line takes the old last one with it, never joined to it.
    assert_eq!(spans(b"a", b"a\nb"), [span(0..1, 0..2)]);
    assert_eq!(spans(b"", b"a\n"), [span(0..0, 0..1)]);
    assert_eq!(spans(b"a\n", b"a\n"), []);
    // A line apart, two changes; next to each other, one.
    assert_eq!(
        spans(b"a\nb\nc\nd\n", b"A\nb\nC\nD\n"),
        [span(0..1, 0..1), span(2..4, 2..4)]
    );
}

#[test]
fn a_carriage_return_inside_a_line_is_told() {
    for (text, inside) in [
        (&b"a\r\nb\r\n"[..], false),
        (b"", false),
        (b"a\rb\n", true),
        (b"a\r\r\n", true),
        (b"a\r", true),
    ] {
        assert_eq!(returns(text), inside, "{text:?}");
    }
}

/// A repository of the tests, with its own configuration only.
struct Fixture {
    _tmp: tempfile::TempDir,
    dir: PathBuf,
}

impl Fixture {
    /// A repository whose `HEAD` has `files`.
    fn new(files: &[(&str, &str)]) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("repo");
        fs::create_dir(&dir).unwrap();
        let repo = Self { _tmp: tmp, dir };
        repo.git(&["init", "-q", "-b", "main"]);
        repo.git(&["config", "core.autocrlf", "false"]);
        if !files.is_empty() {
            for (path, text) in files {
                repo.write(path, text);
            }
            repo.git(&["add", "-A"]);
            repo.git(&["commit", "-q", "-m", "first"]);
        }
        repo
    }

    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(&self.dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    }

    fn write(&self, path: &str, text: &str) {
        fs::write(self.dir.join(path), text).unwrap();
    }

    /// The index's entries: modes, ids and names.
    fn index(&self) -> String {
        self.git(&["ls-files", "--stage"])
    }

    /// The hunks of `path`, each `<line> +<added> -<removed>`, `s` when staged, `w` when whole,
    /// `c` when coarse.
    fn hunks(&self, path: &str) -> Vec<String> {
        let read = read(&self.dir, path).unwrap();
        let shown = read.hunks.into_iter().enumerate().map(|(at, (hunk, _))| {
            assert_eq!(hunk.id as usize, at);
            let mut shown = format!("{} +{} -{}", hunk.line, hunk.added, hunk.removed);
            shown.push_str(if hunk.staged { " s" } else { "" });
            shown.push_str(if hunk.whole { " w" } else { "" });
            shown.push_str(if hunk.coarse { " c" } else { "" });
            shown
        });
        shown.collect()
    }

    /// Why `path` has no hunks, or what they leave out.
    fn note(&self, path: &str) -> String {
        match read(&self.dir, path) {
            Ok(read) => read.note.unwrap_or_default(),
            Err(why) => why,
        }
    }

    /// What `apply_hunk` sends for the hunk `id` of `path` as it is now.
    fn ask(&self, path: &str, action: HunkAction, id: u32) -> HunkAsk {
        let read = read(&self.dir, path).unwrap();
        HunkAsk {
            action,
            id,
            version: read.version,
            index: read.stamp,
        }
    }

    fn apply(&self, path: &str, action: HunkAction, id: u32) -> Result<(), String> {
        apply(&self.dir, path, &self.ask(path, action, id))
    }

    /// Does `action` with every hunk of `path` it is for, the last one first when `last`.
    fn all(&self, path: &str, action: HunkAction, last: bool) {
        let staged = action == HunkAction::Unstage;
        for _ in 0..20 {
            let hunks = read(&self.dir, path).unwrap().hunks;
            let mut left = hunks
                .iter()
                .map(|(hunk, _)| hunk)
                .filter(|h| h.staged == staged);
            let next = if last { left.next_back() } else { left.next() };
            let Some(hunk) = next else {
                return;
            };
            self.apply(path, action, hunk.id).unwrap();
        }
        panic!("{path} never runs out of hunks");
    }
}

/// Files whose every hunk staged must give the index `git add` gives: `.gitattributes`, the text
/// committed, and the one on disk.
const FILES: [(&str, &str, &str); 9] = [
    ("", "a\nb\nc\nd\ne\n", "A\nb\nc\nC\nd\n"),
    // No newline at the end: before, after, both.
    ("", "a\nb", "A\nb\n"),
    ("", "a\nb\n", "A\nb"),
    ("", "a\nb\nc", "A\nb\nC\nd"),
    // `\r\n` kept as it is.
    ("", "a\r\nb\r\nc\r\n", "A\r\nb\r\nC\n"),
    // `\r\n` on disk, `\n` in the index.
    ("* text=auto\n", "a\nb\nc\n", "A\r\nb\r\nC\r\nd"),
    ("* text eol=crlf\n", "a\nb\nc\n", "A\r\nb\nC\r\n"),
    // `\r\n` in both: `text=auto` leaves such a file as it is.
    ("* text=auto\n", "a\r\nb\r\nc\r\n", "A\r\nb\r\nC\r\n"),
    ("", "", "a\nb\n"),
];

#[test]
fn every_hunk_staged_is_the_file_added_and_unstaged_the_file_committed() {
    for (attributes, before, after) in FILES {
        for last in [false, true] {
            let repo = Fixture::new(&[("a.txt", before), ("b.txt", "b\n")]);
            let committed = repo.index();
            repo.write(".git/info/attributes", attributes);
            repo.write("a.txt", after);
            repo.git(&["add", "a.txt"]);
            let added = repo.index();
            assert_ne!(added, committed);
            repo.git(&["read-tree", "HEAD"]);

            repo.all("a.txt", HunkAction::Stage, last);
            assert_eq!(repo.index(), added, "{before:?} {after:?}");
            repo.all("a.txt", HunkAction::Unstage, last);
            assert_eq!(repo.index(), committed, "{before:?} {after:?}");
            let disk = fs::read_to_string(repo.dir.join("a.txt")).unwrap();
            assert_eq!(disk, after);
        }
    }
}

#[test]
fn one_hunk_is_staged_and_unstaged_alone() {
    let repo = Fixture::new(&[("a.txt", "1\n2\n3\n4\n5\n6\n")]);
    repo.write("a.txt", "one\n2\n3\n5\n6\nseven\n");
    assert_eq!(repo.hunks("a.txt"), ["1 +1 -1", "4 +0 -1", "6 +1 -0"]);
    repo.apply("a.txt", HunkAction::Stage, 1).unwrap();
    assert_eq!(repo.git(&["show", ":a.txt"]), "1\n2\n3\n5\n6\n");
    assert_eq!(repo.hunks("a.txt"), ["1 +1 -1", "4 +0 -1 s", "6 +1 -0"]);
    repo.apply("a.txt", HunkAction::Stage, 0).unwrap();
    repo.apply("a.txt", HunkAction::Unstage, 1).unwrap();
    assert_eq!(repo.git(&["show", ":a.txt"]), "one\n2\n3\n4\n5\n6\n");
    // Changed again once staged: what is staged there and what is not, both at that line.
    repo.write("a.txt", "0\nONE\n2\n3\n5\n6\nseven\n");
    assert_eq!(
        repo.hunks("a.txt"),
        ["1 +1 -1 s", "1 +2 -1", "5 +0 -1", "7 +1 -0"]
    );
}

#[test]
fn a_new_and_a_deleted_file_are_one_hunk_each_way() {
    let repo = Fixture::new(&[("gone.txt", "a\nb\n")]);
    repo.write("new.txt", "another\n");
    fs::remove_file(repo.dir.join("gone.txt")).unwrap();
    assert_eq!(repo.hunks("new.txt"), ["1 +1 -0 w"]);
    assert_eq!(repo.hunks("gone.txt"), ["1 +0 -2 w"]);
    for path in ["new.txt", "gone.txt"] {
        repo.apply(path, HunkAction::Stage, 0).unwrap();
    }
    assert_eq!(
        repo.git(&["status", "--porcelain", "--no-renames"]),
        "D  gone.txt\nA  new.txt\n"
    );
    assert_eq!(repo.hunks("new.txt"), ["1 +1 -0 s w"]);
    // Taken out of the index, and there again on disk: both a deletion and a new file.
    repo.write("gone.txt", "c\n");
    assert_eq!(repo.hunks("gone.txt"), ["1 +0 -2 s w", "1 +1 -0 w"]);
    fs::remove_file(repo.dir.join("gone.txt")).unwrap();
    for path in ["new.txt", "gone.txt"] {
        repo.apply(path, HunkAction::Unstage, 0).unwrap();
    }
    assert_eq!(
        repo.git(&["status", "--porcelain"]),
        " D gone.txt\n?? new.txt\n"
    );
    // A new file's later changes are hunks as any other's.
    repo.git(&["add", "new.txt"]);
    repo.write("new.txt", "another\nb\n");
    assert_eq!(repo.hunks("new.txt"), ["1 +1 -0 s w", "2 +1 -0"]);
    // Only announced to git: nothing of it is staged.
    repo.write("later.txt", "a\n");
    repo.git(&["add", "-N", "later.txt"]);
    assert_eq!(repo.hunks("later.txt"), ["1 +1 -0 w"]);
    repo.apply("later.txt", HunkAction::Stage, 0).unwrap();
    assert_eq!(repo.hunks("later.txt"), ["1 +1 -0 s w"]);
    assert_eq!(repo.hunks("nothing.txt"), [""; 0]);
}

#[test]
fn before_the_first_commit_a_file_is_new() {
    let repo = Fixture::new(&[]);
    repo.write("a.txt", "a\n");
    repo.git(&["add", "a.txt"]);
    assert_eq!(repo.hunks("a.txt"), ["1 +1 -0 s w"]);
    repo.apply("a.txt", HunkAction::Unstage, 0).unwrap();
    assert_eq!(repo.hunks("a.txt"), ["1 +1 -0 w"]);
}

#[test]
fn a_renamed_files_hunks_are_against_its_old_text() {
    let text = "1\n2\n3\n4\n5\n6\n7\n8\n";
    let repo = Fixture::new(&[("old.txt", text)]);
    repo.git(&["mv", "old.txt", "new.txt"]);
    assert_eq!(repo.hunks("new.txt"), [""; 0]);
    repo.write("new.txt", &text.replace('3', "three"));
    repo.git(&["add", "new.txt"]);
    repo.write("new.txt", &text.replace('3', "three").replace('7', "seven"));
    assert_eq!(repo.hunks("new.txt"), ["3 +1 -1 s", "7 +1 -1"]);
    repo.apply("new.txt", HunkAction::Unstage, 0).unwrap();
    // Still renamed, with its old text.
    assert_eq!(
        repo.git(&["diff", "--cached", "--name-status", "-M"]),
        "R100\told.txt\tnew.txt\n"
    );
}

#[cfg(unix)]
#[test]
fn a_mode_is_only_staged_with_the_whole_file() {
    use std::os::unix::fs::PermissionsExt;
    let repo = Fixture::new(&[("a.sh", "a\nb\n")]);
    let file = repo.dir.join("a.sh");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(repo.hunks("a.sh"), [""; 0]);
    assert_eq!(repo.note("a.sh"), MODE);
    repo.write("a.sh", "a\nB\n");
    assert_eq!(repo.note("a.sh"), MODE);
    repo.apply("a.sh", HunkAction::Stage, 0).unwrap();
    // Its text, not its mode.
    assert!(repo.index().starts_with("100644 "), "{}", repo.index());
    assert_eq!(repo.git(&["show", ":a.sh"]), "a\nB\n");
    repo.git(&["add", "a.sh"]);
    assert_eq!(repo.note("a.sh"), MODE);
    repo.apply("a.sh", HunkAction::Unstage, 0).unwrap();
    assert!(repo.index().starts_with("100755 "), "{}", repo.index());
    repo.git(&["commit", "-q", "-m", "mode"]);
    assert_eq!(repo.note("a.sh"), "");
}

/// A name git quotes in every way, and that is a pattern.
#[cfg(unix)]
#[test]
fn any_name_is_that_file_only() {
    let path = "[a] \"b\\\n\t\u{fc}*.txt";
    let repo = Fixture::new(&[(path, "1\n2\n3\n"), ("a.txt", "1\n")]);
    repo.write(path, "one\n2\nthree\n");
    repo.write("a.txt", "one\n");
    repo.apply(path, HunkAction::Stage, 1).unwrap();
    assert_eq!(repo.git(&["show", &format!(":{path}")]), "1\n2\nthree\n");
    assert_eq!(
        repo.git(&["diff", "--cached", "--name-only", "-z"]),
        format!("{path}\0")
    );
}

#[test]
fn what_cannot_be_staged_exactly_is_refused() {
    let repo = Fixture::new(&[
        ("a.txt", "a\n"),
        ("skipped.txt", "a\n"),
        ("assumed.txt", "a\n"),
        ("large.txt", "a\n"),
        ("binary.bin", "a\n"),
        ("returns.txt", "a\n"),
        ("id.txt", "$Id$\n"),
        ("filtered.dat", "a\n"),
        ("encoded.utf", "a\n"),
        ("shrunk.txt", &"a\n".repeat(TEXT_LIMIT as usize)),
    ]);
    let attributes = "id.txt ident\n*.dat filter=x\n*.utf working-tree-encoding=UTF-16LE\n";
    repo.write(".git/info/attributes", attributes);
    for path in [
        "skipped.txt",
        "assumed.txt",
        "filtered.dat",
        "shrunk.txt",
        "encoded.utf",
    ] {
        repo.write(path, "b\n");
    }
    repo.git(&["update-index", "--skip-worktree", "skipped.txt"]);
    repo.git(&["update-index", "--assume-unchanged", "assumed.txt"]);
    repo.write("large.txt", &"a".repeat(TEXT_LIMIT as usize + 1));
    repo.write("binary.bin", "a\0\n");
    repo.write("returns.txt", "a\rb\n");
    repo.write("id.txt", "$Id: 0123 $\nb\n");
    let expected = [
        ("skipped.txt", SKIPPED),
        ("assumed.txt", SKIPPED),
        ("large.txt", LARGE),
        ("shrunk.txt", LARGE),
        ("binary.bin", BINARY),
        ("returns.txt", RETURNS),
        ("id.txt", FORM),
        ("filtered.dat", FILTER),
        ("encoded.utf", ENCODING),
        (".git/config", "Hive does not change what is inside .git"),
        ("../a.txt", "not a relative path inside the worktree"),
        ("a.txt", ""),
    ];
    for (path, why) in expected {
        assert_eq!(repo.note(path), why, "{path}");
    }
    // At the limit, it is read.
    repo.write("large.txt", &"a".repeat(TEXT_LIMIT as usize));
    assert_eq!(repo.hunks("large.txt"), ["1 +1 -1"]);
    // And in the index.
    repo.git(&["add", "large.txt"]);
    repo.write("large.txt", "b");
    assert_eq!(repo.hunks("large.txt"), ["1 +1 -1 s", "1 +1 -1"]);
}

#[test]
fn past_the_edits_looked_for_the_changes_are_one_that_is_staged_not_discarded() {
    // Every other line is another: two edits each.
    let text = |other: &str, n: usize| -> String {
        let line = |i: usize| match i % 2 {
            0 => format!("{i}\n"),
            _ => format!("{other}{i}\n"),
        };
        (0..n * 2).map(line).collect()
    };
    let most = anchor::MAX_EDITS / 2;
    let repo = Fixture::new(&[("a.txt", &text("a", most + 1)), ("b.txt", &text("a", most))]);
    repo.write("a.txt", &text("b", most + 1));
    repo.write("b.txt", &text("b", most));
    assert_eq!(repo.hunks("b.txt").len(), most);
    assert_eq!(repo.note("b.txt"), "");
    assert_eq!(repo.hunks("a.txt"), ["2 +1001 -1001 c"]);
    assert_eq!(repo.note("a.txt"), COARSE);
    assert!(COARSE.contains(&anchor::MAX_EDITS.to_string()));
    let ask = repo.ask("a.txt", HunkAction::Discard, 0);
    assert_eq!(without(&repo.dir, "a.txt", &ask), Err(COARSE.to_owned()));
    repo.apply("a.txt", HunkAction::Stage, 0).unwrap();
    // Staged, nothing is said of it.
    assert_eq!(repo.hunks("a.txt"), ["2 +1001 -1001 s c"]);
    assert_eq!(repo.note("a.txt"), "");
    // At the edge: as many lines as edits looked for.
    let span = |old: usize, new: usize| Span {
        old: 1..old + 1,
        new: 1..new + 1,
    };
    assert!(!coarse(&span(400, 600)));
    assert!(coarse(&span(400, 601)));
}

#[test]
fn a_name_is_quoted_as_git_does() {
    assert_eq!(quoted("a b~/\"q\\"), "a b~/\\\"q\\\\");
    assert_eq!(quoted("é\u{1f}\u{7f}"), "\\303\\251\\037\\177");
}

#[test]
fn a_replaced_object_is_taken_as_it_is() {
    let repo = Fixture::new(&[("a.txt", "a\nb\n")]);
    repo.write("a.txt", "one\nb\n");
    let id = |text: &str| {
        repo.write("text", text);
        let id = repo.git(&["hash-object", "-w", "text"]);
        id.trim().to_owned()
    };
    let (other, new, old) = (id("other\n"), id("one\nb\n"), id("a\nb\n"));
    for replaced in [&new, &old] {
        repo.git(&["replace", replaced, &other]);
    }
    assert_eq!(repo.hunks("a.txt"), ["1 +1 -1"]);
    repo.apply("a.txt", HunkAction::Stage, 0).unwrap();
    assert!(repo.index().contains(&new), "{}", repo.index());
}

#[test]
fn a_file_with_conflicts_is_refused() {
    let repo = Fixture::new(&[("a.txt", "a\n")]);
    repo.git(&["switch", "-q", "-c", "other"]);
    repo.write("a.txt", "b\n");
    repo.git(&["commit", "-q", "-a", "-m", "b"]);
    repo.git(&["switch", "-q", "main"]);
    repo.write("a.txt", "c\n");
    repo.git(&["commit", "-q", "-a", "-m", "c"]);
    // It exits with 1, by the conflict.
    let mut merge = Command::new("git");
    merge
        .arg("-C")
        .arg(&repo.dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"]);
    merge.args(["merge", "-q", "other"]).output().unwrap();
    assert_eq!(repo.note("a.txt"), CONFLICT);
}

#[cfg(unix)]
#[test]
fn links_and_folders_are_refused() {
    use std::os::unix::fs::symlink;
    let repo = Fixture::new(&[("a.txt", "a\n"), ("b.txt", "b\n")]);
    symlink("a.txt", repo.dir.join("link")).unwrap();
    repo.git(&["add", "link"]);
    repo.git(&["commit", "-q", "-m", "link"]);
    // A link on disk, one in the index, and one in `HEAD`.
    assert_eq!(repo.note("link"), KIND);
    fs::remove_file(repo.dir.join("link")).unwrap();
    repo.write("link", "text\n");
    assert_eq!(repo.note("link"), KIND);
    repo.git(&["add", "link"]);
    assert_eq!(repo.note("link"), KIND);
    fs::remove_file(repo.dir.join("b.txt")).unwrap();
    symlink("a.txt", repo.dir.join("b.txt")).unwrap();
    assert_eq!(repo.note("b.txt"), KIND);
    // A folder where a file was: git's files in it are not that file.
    fs::remove_file(repo.dir.join("a.txt")).unwrap();
    fs::create_dir(repo.dir.join("a.txt")).unwrap();
    assert_eq!(repo.note("a.txt"), KIND);
    repo.write("a.txt/in.txt", "a\n");
    repo.git(&["add", "-A"]);
    fs::remove_dir_all(repo.dir.join("a.txt")).unwrap();
    assert_eq!(repo.hunks("a.txt"), ["1 +0 -1 s w"]);
}

#[cfg(unix)]
#[test]
fn reading_runs_none_of_the_repositorys_programs_and_staging_none_for_the_file() {
    let repo = Fixture::new(&[("a.txt", "a\n"), ("b.txt", "b\n")]);
    let ran = repo.dir.join("ran");
    let program = format!("echo >> '{}'; cat", ran.display());
    for key in [
        "filter.x.clean",
        "filter.x.smudge",
        "diff.x.textconv",
        "diff.x.command",
    ] {
        repo.git(&["config", key, &program]);
    }
    repo.git(&["config", "filter.x.required", "true"]);
    repo.git(&["config", "core.fsmonitor", &program]);
    repo.git(&["config", "diff.external", &program]);
    repo.write(".git/info/attributes", "* diff=x\nb.txt filter=x\n");
    repo.write("a.txt", "A\n");
    repo.write("b.txt", "B\n");
    assert_eq!(repo.note("b.txt"), FILTER);
    // The driver comes between the check and the read: still not run.
    let raced = Repo::of(&repo.dir, "b.txt").unwrap().work().unwrap();
    assert!(raced.oid.is_some());
    assert_eq!(repo.hunks("a.txt"), ["1 +1 -1"]);
    assert!(!ran.exists());
    // Writing the index, git looks again at any other file written in the same second, as for
    // `git add`: through its filter, so here there is none.
    repo.write(".git/info/attributes", "* diff=x\n");
    repo.apply("a.txt", HunkAction::Stage, 0).unwrap();
    assert_eq!(repo.hunks("a.txt"), ["1 +1 -1 s"]);
    assert!(!ran.exists());
}

#[test]
fn a_hunk_of_another_file_index_or_head_is_refused() {
    let repo = Fixture::new(&[("a.txt", "1\n2\n3\n")]);
    repo.write("a.txt", "one\n2\nthree\n");
    let stage = repo.ask("a.txt", HunkAction::Stage, 0);
    let refused = |ask: &HunkAsk| assert_eq!(apply(&repo.dir, "a.txt", ask).unwrap_err(), MOVED);
    // No such hunk, and one that is not staged.
    refused(&HunkAsk {
        id: 2,
        ..stage.clone()
    });
    refused(&HunkAsk {
        action: HunkAction::Unstage,
        ..stage.clone()
    });
    // The file moved, with as many hunks.
    repo.write("a.txt", "ONE\n2\nthree\n");
    refused(&stage);
    repo.write("a.txt", "one\n2\nthree\n");
    // The index moved.
    repo.apply("a.txt", HunkAction::Stage, 1).unwrap();
    refused(&stage);
    // `HEAD` moved.
    let unstage = repo.ask("a.txt", HunkAction::Unstage, 1);
    repo.git(&["commit", "-q", "--allow-empty", "-m", "same"]);
    repo.git(&["read-tree", "HEAD"]);
    refused(&unstage);
    assert_eq!(repo.git(&["diff", "--cached", "--name-only"]), "");
    assert_eq!(repo.hunks("a.txt"), ["1 +1 -1"]);
}

#[test]
fn the_index_is_only_replaced_when_it_holds_what_was_read() {
    let repo = Fixture::new(&[("a.txt", "a\n")]);
    let at = Repo::of(&repo.dir, "a.txt").unwrap();
    let was = at.entry().unwrap().unwrap().oid;
    let before = repo.index();
    let other = at.hash(&["-w", "--stdin"], b"other\n").unwrap();
    // Someone staged between the read and the write.
    assert_eq!(put(&at, &other, b"b\n").unwrap_err(), MOVED);
    // Git is at work there: its own words.
    repo.write(".git/index.lock", "");
    let why = put(&at, &was, b"b\n").unwrap_err();
    assert!(why.contains("index.lock"), "{why}");
    assert_eq!(repo.index(), before);
    fs::remove_file(repo.dir.join(".git/index.lock")).unwrap();
    put(&at, &was, b"b\n").unwrap();
    assert_eq!(repo.git(&["show", ":a.txt"]), "b\n");
}

#[test]
fn what_git_says_of_a_file_is_parsed() {
    let id = "1".repeat(40);
    let work = format!("diff --git a/a b/a\nold mode 100644\nnew mode 100755\nindex 00..{id}\n");
    let parsed = parse_work(work.as_bytes());
    let expected = Work {
        oid: Some(id.clone()),
        mode: true,
        announced: false,
    };
    assert_eq!(parsed, expected);
    let new = format!("new file mode 100644\nindex 00..{id} 100644\n@@ -0,0 +1 @@\nindex 1..2\n");
    let parsed = parse_work(new.as_bytes());
    let expected = Work {
        oid: Some(id.clone()),
        mode: false,
        announced: true,
    };
    assert_eq!(parsed, expected);
    assert_eq!(parse_work(b""), Work::default());

    let at = |mode: &str| At {
        mode: mode.into(),
        oid: id.clone(),
    };
    let none = "0".repeat(40);
    let raw = format!(
        ":100644 000000 {id} {none} D\0d\0:100644 100644 {id} {none} R100\0old\0new\0\
         :000000 100644 {none} {id} A\0a\0:120000 100644 {id} {none} T\0t\0"
    );
    let staged = |path: &str| parse_staged(raw.as_bytes(), path);
    assert_eq!(staged("d"), Some(Some(at("100644"))));
    assert_eq!(staged("new"), Some(Some(at("100644"))));
    assert_eq!(staged("old"), None);
    assert_eq!(staged("a"), Some(None));
    assert_eq!(staged("t"), Some(Some(at("120000"))));
    assert_eq!(parse_staged(b":100644\0a\0", "a"), None);
}

/// A discard's requests, with the copies Hive keeps in a folder of their own.
#[cfg(unix)]
struct Kept {
    repo: Fixture,
    tmp: tempfile::TempDir,
    projects: Projects,
    snapshots: Snapshots,
}

/// What a discard answered: its save, and why it did nothing.
#[cfg(unix)]
type Discarded = (Option<u64>, Option<String>);

#[cfg(unix)]
impl Kept {
    fn new(repo: Fixture) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let projects = Projects::load(
            tmp.path().join("spaces.json"),
            &tmp.path().join("projects.json"),
        );
        projects.add(&repo.dir.display().to_string()).unwrap();
        let snapshots = Snapshots::new(tmp.path().join("snapshots"));
        Self {
            repo,
            tmp,
            projects,
            snapshots,
        }
    }

    fn id(&self) -> String {
        let dir = crate::paths::canonical(&self.repo.dir).unwrap();
        dir.display().to_string()
    }

    fn send(&self, path: &str, ask: &HunkAsk, may: &dyn Fn() -> io::Result<()>) -> Discarded {
        let of = (&self.projects, &self.snapshots);
        let reply = discard(of, (self.id(), path.to_owned()), ask, 10_000, may);
        let Control::FileHunks { save, failed, .. } = reply else {
            panic!("{reply:?}")
        };
        (save, failed)
    }

    fn discard(&self, path: &str, id: u32) -> Discarded {
        let ask = self.repo.ask(path, HunkAction::Discard, id);
        self.send(path, &ask, &|| Ok(()))
    }

    fn undo(&self, save: Option<u64>) {
        let id = self.id();
        let at = Place {
            dir: &self.repo.dir,
            id: &id,
        };
        let undone = self.snapshots.undo(at, save.unwrap(), 20_000, &|| Ok(()));
        assert_eq!(undone.unwrap().unwrap().files, 1);
    }

    fn disk(&self, path: &str) -> String {
        fs::read_to_string(self.repo.dir.join(path)).unwrap()
    }
}

#[cfg(unix)]
#[test]
fn a_change_is_discarded_alone_and_undone() {
    use crate::cow::attributes;
    use std::os::unix::fs::PermissionsExt;
    let kept = Kept::new(Fixture::new(&[("a.sh", "1\n2\n3"), ("b.txt", "b\n")]));
    let repo = &kept.repo;
    let (first, last) = ("one\n2\n3", "1\n2\nthree\nfour\n");
    repo.write("a.sh", first);
    repo.git(&["add", "a.sh"]);
    let text = format!("0\n{}", last.replace("1\n", "one\n"));
    repo.write("a.sh", &text);
    repo.write("b.txt", "B\n");
    let file = repo.dir.join("a.sh");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o750)).unwrap();
    attributes::set(&file, c"user.hive", b"kept");
    let index = repo.index();
    assert_eq!(repo.hunks("a.sh"), ["1 +1 -0", "2 +1 -1 s", "4 +2 -1"]);
    let (save, failed) = kept.discard("a.sh", 2);
    assert_eq!(failed, None);
    // The index's lines, not `HEAD`'s, and without the newline they never had.
    assert_eq!(kept.disk("a.sh"), "0\none\n2\n3");
    let (again, _) = kept.discard("a.sh", 0);
    assert_eq!(kept.disk("a.sh"), first);
    let mode = fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o750);
    let attribute = || attributes::get(&file, c"user.hive");
    assert_eq!(attribute().as_deref(), Some(&b"kept"[..]));
    // The last one first, each back to what it was.
    kept.undo(again);
    kept.undo(save);
    assert_eq!(
        (kept.disk("a.sh"), kept.disk("b.txt")),
        (text, "B\n".into())
    );
    assert_eq!(repo.index(), index);
}

#[cfg(unix)]
#[test]
fn a_change_in_a_file_with_its_own_line_ends_keeps_them() {
    let kept = Kept::new(Fixture::new(&[("a.txt", "1\n2\n3\n")]));
    kept.repo.write(".git/info/attributes", "* text=auto\n");
    kept.repo.write("a.txt", "one\r\n2\r\nthree\r\n");
    assert_eq!(kept.discard("a.txt", 0).1, None);
    assert_eq!(kept.disk("a.txt"), "1\r\n2\r\nthree\r\n");
    kept.repo.write("a.txt", "one\r\n2\nthree\r\n");
    assert_eq!(kept.discard("a.txt", 0), (None, Some(ENDINGS.to_owned())));
    assert_eq!(kept.disk("a.txt"), "one\r\n2\nthree\r\n");
}

#[cfg(unix)]
#[test]
fn a_discard_that_may_not_be_changes_nothing() {
    let repo = Fixture::new(&[("a.txt", "1\n2\n3\n"), ("gone.txt", "g\n")]);
    let kept = Kept::new(repo);
    let repo = &kept.repo;
    repo.write("a.txt", "one\n2\nthree\n");
    repo.write("new.txt", "n\n");
    fs::remove_file(repo.dir.join("gone.txt")).unwrap();
    let refused = |why: &str| (None, Some(why.to_owned()));
    for path in ["new.txt", "gone.txt"] {
        let why = kept.discard(path, 0).1.unwrap();
        assert!(
            [WHOLE, "it is not in the folder as git says"].contains(&why.as_str()),
            "{why}"
        );
    }
    assert_eq!(kept.disk("new.txt"), "n\n");
    let ask = repo.ask("a.txt", HunkAction::Discard, 0);
    // An agent works there, from the start or only once it is all ready.
    let works = || Err(io::Error::other("works"));
    assert_eq!(kept.send("a.txt", &ask, &works), refused("works"));
    let asks = std::cell::Cell::new(0);
    let later = || {
        asks.set(asks.get() + 1);
        if asks.get() > 1 { works() } else { Ok(()) }
    };
    assert_eq!(kept.send("a.txt", &ask, &later), refused("works"));
    assert_eq!(asks.get(), 2);
    // Written right after it was read.
    let writes = || {
        repo.write("a.txt", "ONE\n2\nthree\n");
        Ok(())
    };
    assert_eq!(kept.send("a.txt", &ask, &writes), refused(MOVED));
    assert_eq!(kept.disk("a.txt"), "ONE\n2\nthree\n");
    // Asked of what was shown before; one that is staged; and never by the index's way.
    repo.write("a.txt", "one\n2\nthree\n");
    repo.apply("a.txt", HunkAction::Stage, 0).unwrap();
    let ready = || Ok(());
    assert_eq!(kept.send("a.txt", &ask, &ready), refused(MOVED));
    assert_eq!(kept.discard("a.txt", 0), refused(MOVED));
    let index = repo.index();
    let why = repo.apply("a.txt", HunkAction::Discard, 1).unwrap_err();
    assert_eq!((why.as_str(), repo.index()), (MOVED, index));
    assert_eq!(kept.disk("a.txt"), "one\n2\nthree\n");
    // In the middle of a merge.
    let ask = repo.ask("a.txt", HunkAction::Discard, 1);
    let head = fs::read(repo.dir.join(".git/refs/heads/main")).unwrap();
    fs::write(repo.dir.join(".git/MERGE_HEAD"), head).unwrap();
    let why = kept.send("a.txt", &ask, &ready).1.unwrap();
    assert!(why.contains("merge"), "{why}");
    assert_eq!(kept.disk("a.txt"), "one\n2\nthree\n");
    // Nothing was kept for what was not done.
    let id = kept.id();
    let at = Place {
        dir: &repo.dir,
        id: &id,
    };
    assert_eq!(kept.snapshots.saves(at).unwrap(), []);
    // Not a worktree Hive follows.
    let of = (&kept.projects, &kept.snapshots);
    let nowhere = ("/nowhere".to_owned(), "a.txt".to_owned());
    let reply = discard(of, nowhere, &ask, 1, &ready);
    let Control::FileHunks { note, save, .. } = reply else {
        panic!("{reply:?}")
    };
    assert_eq!(save, None);
    assert!(note.unwrap().contains("/nowhere"));
    assert!(kept.tmp.path().exists());
}

#[test]
fn a_discard_that_stopped_with_the_file_changed_tells_its_save_too() {
    let of = || ("w".to_owned(), "a.txt".to_owned());
    let saved = |done: Doing| match told(of(), done, Err("n".to_owned())) {
        Control::FileHunks {
            save, failed, note, ..
        } => (save, failed, note),
        other => panic!("{other:?}"),
    };
    let (why, note) = (|| Some("why".to_owned()), || Some("n".to_owned()));
    assert_eq!(saved(Ok(Some(7))), (Some(7), None, note()));
    assert_eq!(saved(Err(("why".into(), None))), (None, why(), note()));
    let left = Failed {
        message: "why".into(),
        files: 1,
        save: Some(7),
    };
    assert_eq!(saved(Err(stopped(left))), (Some(7), why(), note()));
}

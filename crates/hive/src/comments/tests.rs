use std::cell::RefCell;
use std::collections::HashMap;

use super::*;

/// A worktree's files in memory, for the comments to read; a file set to `Err` cannot be read.
#[derive(Default)]
struct Files(RefCell<HashMap<String, io::Result<Vec<u8>>>>);

impl Files {
    fn set(&self, file: &str, text: &str) {
        self.0
            .borrow_mut()
            .insert(file.to_owned(), Ok(text.as_bytes().to_vec()));
    }

    fn unreadable(&self, file: &str) {
        let err = io::Error::other("not a regular file");
        self.0.borrow_mut().insert(file.to_owned(), Err(err));
    }

    fn remove(&self, file: &str) {
        self.0.borrow_mut().remove(file);
    }

    /// `file` resolves into `.git` now: its read is refused as `file::open_outside_git` does.
    fn linked_into_git(&self, file: &str) {
        let err = io::Error::other(crate::file::InGit);
        self.0.borrow_mut().insert(file.to_owned(), Err(err));
    }

    fn read(&self, file: &str) -> io::Result<Option<Vec<u8>>> {
        match self.0.borrow().get(file) {
            None => Ok(None),
            Some(Ok(bytes)) => Ok(Some(bytes.clone())),
            Some(Err(err)) if crate::file::refused_in_git(err) => {
                Err(io::Error::other(crate::file::InGit))
            }
            Some(Err(err)) => Err(io::Error::other(err.to_string())),
        }
    }
}

struct Fixture {
    tmp: tempfile::TempDir,
    worktree: String,
    files: Files,
    comments: Comments,
}

impl Fixture {
    fn new() -> Self {
        Self::with_limits(FILE_LIMIT, 3)
    }

    fn with_limits(limit: u64, most: usize) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("wt");
        std::fs::create_dir(&dir).unwrap();
        let comments = Comments::with_limits(tmp.path().join("hive/comments.json"), limit, most);
        Self {
            worktree: dir.display().to_string(),
            tmp,
            files: Files::default(),
            comments,
        }
    }

    fn store(&self) -> PathBuf {
        self.tmp.path().join("hive/comments.json")
    }

    fn handle(&self, request: Request) -> io::Result<Vec<ReviewComment>> {
        let read = |file: &str| self.files.read(file);
        self.comments.handle(&self.worktree, &read, request)
    }

    fn list(&self) -> Vec<ReviewComment> {
        self.handle(Request::List).unwrap()
    }

    fn add(&self, file: &str, from: u32, to: u32, body: &str) -> io::Result<Vec<ReviewComment>> {
        self.handle(Request::Add {
            file: file.to_owned(),
            lines: (from, to),
            body: body.to_owned(),
            author: Author::person("ana", ""),
            ms: 42,
        })
    }

    /// Each comment's place and whether it is outdated.
    fn places(&self) -> Vec<(u32, u32, bool)> {
        let comments = self.list();
        comments
            .iter()
            .map(|c| (c.from, c.to, c.outdated))
            .collect()
    }
}

/// Ana, who writes the fixture's comments, not the owner.
fn ana() -> Asking {
    Asking {
        login: "ana".into(),
        owner: false,
        also: None,
    }
}

/// `n` lines `line 1` … `line n`, each with enough text to be found on its own.
fn numbered(n: usize) -> Vec<String> {
    (1..=n).map(|i| format!("let line_{i} = {i};")).collect()
}

fn text(lines: &[String]) -> String {
    lines.iter().map(|l| format!("{l}\n")).collect()
}

fn strings(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|&l| l.to_owned()).collect()
}

#[test]
fn a_comment_keeps_its_lines_text_context_and_author_across_restarts() {
    let fx = Fixture::new();
    fx.files.set("src/a.rs", &text(&numbered(10)));
    let added = fx.add("src/a.rs", 4, 5, "  why two?\n").unwrap();
    let expected = ReviewComment {
        id: 1,
        file: "src/a.rs".into(),
        from: 4,
        to: 5,
        body: "why two?".into(),
        code: strings(&["let line_4 = 4;", "let line_5 = 5;"]),
        before: strings(&["let line_1 = 1;", "let line_2 = 2;", "let line_3 = 3;"]),
        after: strings(&["let line_6 = 6;", "let line_7 = 7;", "let line_8 = 8;"]),
        author: "ana".into(),
        author_name: None,
        ms: 42,
        resolved: false,
        outdated: false,
        edited: None,
        can_edit: false,
        can_delete: false,
    };
    assert_eq!(added, vec![expected.clone()]);
    assert!(fx.comments.has(&fx.worktree));
    assert!(!fx.comments.has("/elsewhere"));
    // Kept in Hive's folder: another service run lists it.
    let again = Comments::new(fx.store());
    assert_eq!(again.most, 500);
    let read = |file: &str| fx.files.read(file);
    assert_eq!(
        again.handle(&fx.worktree, &read, Request::List).unwrap(),
        vec![expected]
    );
    // A second comment gets the next id, and both are listed oldest first.
    let both = fx.add("src/a.rs", 1, 1, "first line").unwrap();
    assert_eq!(both.iter().map(|c| c.id).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(both[1].before, Vec::<String>::new());
}

#[test]
fn a_comment_follows_its_code_through_edits_above_and_below() {
    let fx = Fixture::new();
    let mut lines = numbered(20);
    lines[9] = "}".into();
    fx.files.set("a.rs", &text(&lines));
    // A lone `}` cannot be found by its text: the diff of the kept hashes follows it.
    fx.add("a.rs", 10, 10, "close here?").unwrap();
    fx.add("a.rs", 12, 14, "this block").unwrap();
    lines.insert(0, "use std::io;".into());
    lines.insert(0, "// header".into());
    lines.push("trailing();".into());
    fx.files.set("a.rs", &text(&lines));
    assert_eq!(fx.places(), [(12, 12, false), (14, 16, false)]);
    // Lines removed above.
    lines.drain(0..5);
    fx.files.set("a.rs", &text(&lines));
    assert_eq!(fx.places(), [(7, 7, false), (9, 11, false)]);
    let list = fx.list();
    assert_eq!(
        list[1].code,
        strings(&[
            "let line_12 = 12;",
            "let line_13 = 13;",
            "let line_14 = 14;"
        ])
    );
    assert_eq!(list[0].code, strings(&["}"]));
    // A line added inside the block: it is found nowhere whole, so it is outdated.
    lines.insert(10, "inserted();".into());
    fx.files.set("a.rs", &text(&lines));
    assert_eq!(fx.places(), [(7, 7, false), (9, 11, true)]);
}

#[test]
fn moved_code_is_found_nearest_to_where_it_was() {
    let fx = Fixture::new();
    let mut lines = numbered(30);
    fx.files.set("a.rs", &text(&lines));
    fx.add("a.rs", 5, 6, "moved?").unwrap();
    // Cut and pasted far below: the diff loses it, its text finds it.
    let block: Vec<String> = lines.drain(4..6).collect();
    lines.splice(20..20, block.clone());
    fx.files.set("a.rs", &text(&lines));
    assert_eq!(fx.places(), [(21, 22, false)]);
    let list = fx.list();
    assert_eq!(list[0].before[2], "let line_22 = 22;");
    // Copies of it: the one with its context wins, then the nearest.
    lines.splice(0..0, block.clone());
    lines.splice(10..10, block);
    fx.files.set("a.rs", &text(&lines));
    assert_eq!(fx.places(), [(25, 26, false)]);
}

#[test]
fn a_comment_whose_code_is_gone_is_outdated_and_comes_back_with_it() {
    let fx = Fixture::new();
    let lines = numbered(8);
    fx.files.set("a.rs", &text(&lines));
    fx.add("a.rs", 3, 3, "keep?").unwrap();
    let mut changed = lines.clone();
    changed[2] = "let line_3 = 33;".into();
    fx.files.set("a.rs", &text(&changed));
    let list = fx.list();
    // Listed still, at its last place, with its last text; no hashes kept for its file.
    assert_eq!((list[0].from, list[0].to, list[0].outdated), (3, 3, true));
    assert_eq!(list[0].code, strings(&["let line_3 = 3;"]));
    let store: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(fx.store()).unwrap()).unwrap();
    assert_eq!(store[&fx.worktree]["files"], serde_json::json!({}));
    // Still outdated while the file changes elsewhere.
    changed.insert(0, "// new".into());
    fx.files.set("a.rs", &text(&changed));
    assert_eq!(fx.places(), [(3, 3, true)]);
    // The text back (a revert), one line lower: placed again.
    changed[3] = "let line_3 = 3;".into();
    fx.files.set("a.rs", &text(&changed));
    assert_eq!(fx.places(), [(4, 4, false)]);
    // The file deleted: outdated; back as it was: placed again.
    fx.files.remove("a.rs");
    assert_eq!(fx.places(), [(4, 4, true)]);
    fx.files.set("a.rs", &text(&changed));
    assert_eq!(fx.places(), [(4, 4, false)]);
    // A trivial line whose place is gone cannot be found by its text: outdated.
    let mut braces = changed.clone();
    braces[5] = "}".into();
    fx.files.set("a.rs", &text(&braces));
    fx.add("a.rs", 6, 6, "brace").unwrap();
    braces.remove(5);
    fx.files.set("a.rs", &text(&braces));
    assert_eq!(fx.places(), [(4, 4, false), (6, 6, true)]);
}

#[test]
fn a_file_that_cannot_be_read_keeps_its_comments_where_they_were() {
    let fx = Fixture::new();
    fx.files.set("a.rs", &text(&numbered(5)));
    fx.add("a.rs", 2, 2, "x").unwrap();
    let saved = std::fs::read(fx.store()).unwrap();
    fx.files.unreadable("a.rs");
    assert_eq!(fx.places(), [(2, 2, false)]);
    // Grown past the lines followed: the same.
    fx.files.set("a.rs", &text(&numbered(FILE_LINES + 1)));
    assert_eq!(fx.places(), [(2, 2, false)]);
    assert_eq!(std::fs::read(fx.store()).unwrap(), saved);
}

/// 32.19: a commented file that resolves into `.git` now (a link there) keeps none of the lines
/// its comments quoted, saved or listed; out of it again, they are found and quote it again.
#[test]
fn a_file_now_in_git_keeps_none_of_its_comments_lines() {
    let fx = Fixture::new();
    fx.files.set("a.rs", &text(&numbered(10)));
    fx.files.set("b.rs", "fn b() {}\n");
    fx.add("a.rs", 4, 5, "why?").unwrap();
    fx.add("b.rs", 1, 1, "and this").unwrap();
    fx.files.linked_into_git("a.rs");
    let listed = fx.list();
    let lines = |c: &ReviewComment| (c.code.len(), c.before.len(), c.after.len());
    assert_eq!(lines(&listed[0]), (0, 0, 0));
    assert_eq!(
        (listed[0].from, listed[0].to, listed[0].outdated),
        (4, 5, true)
    );
    let saved = std::fs::read_to_string(fx.store()).unwrap();
    assert!(!saved.contains("line_"), "{saved}");
    // The other file's are as they were.
    assert_eq!(listed[1].code, ["fn b() {}"]);
    assert!(!listed[1].outdated);
    // Out of `.git`, unchanged: placed and quoted again.
    fx.files.set("a.rs", &text(&numbered(10)));
    let back = fx.list();
    assert_eq!(lines(&back[0]), (2, 3, 3));
    assert_eq!(
        back[0].code,
        strings(&["let line_4 = 4;", "let line_5 = 5;"])
    );
    assert!(!back[0].outdated);
}

/// 32.19: a comment a teammate does not see (on a file in `.git`) is to them as one that does
/// not exist: neither resolved, edited nor deleted, its author's though it is; the owner's
/// requests change it.
#[test]
fn a_teammate_changes_no_comment_it_does_not_see() {
    let fx = Fixture::new();
    fx.files.set(".git/config", "[core]\n");
    fx.files.set("a.rs", &text(&numbered(5)));
    fx.add(".git/config", 1, 1, "hidden").unwrap();
    fx.add("a.rs", 1, 1, "seen").unwrap();
    let owner = Asking {
        owner: true,
        ..ana()
    };
    let read = |file: &str| fx.files.read(file);
    let handle = |request| fx.comments.handle_changed(&fx.worktree, &read, request);
    let resolve = |id, by: &Asking| Request::Resolve {
        id,
        resolved: true,
        by: by.clone(),
    };
    let edit = |id, by: &Asking| Request::Edit {
        id,
        body: "changed".into(),
        by: by.clone(),
        ms: 7,
    };
    let delete = |id, by: &Asking| Request::Delete { id, by: by.clone() };
    assert!(ana().sees(&fx.list()[1]) && !ana().sees(&fx.list()[0]));
    assert!(!handle(resolve(1, &ana())).unwrap().1);
    let err = handle(edit(1, &ana())).unwrap_err().to_string();
    assert_eq!(err, "it was deleted");
    assert!(!handle(delete(1, &ana())).unwrap().1);
    assert_eq!(fx.list()[0].body, "hidden");
    assert!(!fx.list()[0].resolved);
    // The one she sees, she changes.
    assert!(handle(resolve(2, &ana())).unwrap().1);
    // The owner changes the hidden one.
    assert!(handle(resolve(1, &owner)).unwrap().1);
    assert_eq!(handle(edit(1, &owner)).unwrap().0[0].body, "changed");
    let (left, changed) = handle(delete(1, &owner)).unwrap();
    assert!(changed);
    assert_eq!(left.iter().map(|c| c.id).collect::<Vec<_>>(), [2]);
}

#[test]
fn an_outdated_comment_is_found_by_its_text_only() {
    let fx = Fixture::new();
    let mut lines = numbered(10);
    fx.files.set("a.rs", &text(&lines));
    fx.add("a.rs", 2, 2, "placed").unwrap();
    fx.add("a.rs", 5, 5, "gone").unwrap();
    lines[4] = "let line_5 = 55;".into();
    fx.files.set("a.rs", &text(&lines));
    assert_eq!(fx.places(), [(2, 2, false), (5, 5, true)]);
    // Its old place stays together in the kept hashes, but its text is not there.
    lines.insert(0, "// top".into());
    fx.files.set("a.rs", &text(&lines));
    assert_eq!(fx.places(), [(3, 3, false), (5, 5, true)]);
}

#[test]
fn a_long_file_is_followed_by_text_alone() {
    let fx = Fixture::new();
    let mut lines = numbered(SNAPSHOT_LINES + 1);
    lines[99] = "}".into();
    fx.files.set("big.rs", &text(&lines));
    fx.add("big.rs", 50, 51, "a").unwrap();
    fx.add("big.rs", 100, 100, "b").unwrap();
    // No hashes kept for it.
    assert!(
        !std::fs::read_to_string(fx.store())
            .unwrap()
            .contains("big.rs\":\"")
    );
    // Unchanged: both stay; changed below them, too (the lone `}` where it was).
    assert_eq!(fx.places(), [(50, 51, false), (100, 100, false)]);
    lines[500] = "changed();".into();
    fx.files.set("big.rs", &text(&lines));
    assert_eq!(fx.places(), [(50, 51, false), (100, 100, false)]);
    lines.insert(0, "// top".into());
    fx.files.set("big.rs", &text(&lines));
    assert_eq!(fx.places(), [(51, 52, false), (100, 100, true)]);
}

#[test]
fn resolved_comments_stay_listed_and_deleted_ones_go() {
    let fx = Fixture::new();
    fx.files.set("a.rs", &text(&numbered(5)));
    fx.files.set("b.rs", &text(&numbered(5)));
    fx.add("a.rs", 1, 1, "one").unwrap();
    fx.add("b.rs", 2, 2, "two").unwrap();
    let resolved = fx
        .handle(Request::Resolve {
            id: 1,
            resolved: true,
            by: ana(),
        })
        .unwrap();
    assert_eq!(
        resolved.iter().map(|c| c.resolved).collect::<Vec<_>>(),
        [true, false]
    );
    let open = fx
        .handle(Request::Resolve {
            id: 1,
            resolved: false,
            by: ana(),
        })
        .unwrap();
    assert!(!open[0].resolved);
    // An unknown id changes nothing.
    assert_eq!(
        fx.handle(Request::Resolve {
            id: 9,
            resolved: true,
            by: ana(),
        })
        .unwrap(),
        open
    );
    assert_eq!(
        fx.handle(Request::Delete { id: 9, by: ana() }).unwrap(),
        open
    );
    let left = fx.handle(Request::Delete { id: 2, by: ana() }).unwrap();
    assert_eq!(left.iter().map(|c| c.id).collect::<Vec<_>>(), [1]);
    // The deleted comment's file is no longer followed.
    assert!(
        !std::fs::read_to_string(fx.store())
            .unwrap()
            .contains("b.rs")
    );
    assert!(
        fx.handle(Request::Delete { id: 1, by: ana() })
            .unwrap()
            .is_empty()
    );
    assert!(!fx.comments.has(&fx.worktree));
    // Only the last id is left: a late request about a deleted comment never hits a new one.
    let empty = serde_json::json!({ &fx.worktree: { "next": 2, "comments": [], "files": {}, "digests": {} } });
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(fx.store()).unwrap())
            .unwrap(),
        empty
    );
    assert_eq!(fx.add("a.rs", 1, 1, "again").unwrap()[0].id, 3);
    fx.comments
        .forget(std::slice::from_ref(&fx.worktree))
        .unwrap();
    assert!(fx.list().is_empty());
}

#[test]
fn comments_have_limits() {
    let fx = Fixture::new();
    fx.files.set("a.rs", &text(&numbered(LINES_MOST + 2)));
    let refused = |from, to, body: &str| fx.add("a.rs", from, to, body).unwrap_err().to_string();
    assert_eq!(refused(1, 1, " \n"), "a comment needs some text");
    let long = "é".repeat(BODY_MOST + 1);
    assert_eq!(refused(1, 1, &long), "a comment is at most 4000 characters");
    assert_eq!(refused(0, 1, "x"), "a comment is on 1 to 1000 lines");
    assert_eq!(refused(2, 1, "x"), "a comment is on 1 to 1000 lines");
    assert_eq!(refused(1, 1001, "x"), "a comment is on 1 to 1000 lines");
    assert_eq!(refused(2, 1002, "x"), "a comment is on 1 to 1000 lines");
    assert_eq!(
        refused(1003, 1003, "x"),
        "a.rs has no line 1003 (it has 1002)"
    );
    assert_eq!(
        fx.add("gone.rs", 1, 1, "x").unwrap_err().to_string(),
        "gone.rs does not exist"
    );
    fx.files.unreadable("bad");
    assert_eq!(
        fx.add("bad", 1, 1, "x").unwrap_err().to_string(),
        "not a regular file"
    );
    fx.files.set("huge.rs", &text(&numbered(FILE_LINES + 1)));
    assert_eq!(
        fx.add("huge.rs", 1, 1, "x").unwrap_err().to_string(),
        "huge.rs has more than 50000 lines"
    );
    // At the edges: accepted.
    let body = "é".repeat(BODY_MOST);
    let added = fx.add("a.rs", 2, LINES_MOST as u32 + 1, &body).unwrap();
    assert_eq!(added[0].code.len(), QUOTE_LINES);
    assert_eq!(fx.list().len(), 1);
    // The count.
    for _ in 1..3 {
        fx.add("a.rs", 1, 1, "x").unwrap();
    }
    assert_eq!(
        refused(1, 1, "x"),
        "a worktree has at most 3 comments: delete some first"
    );
}

#[test]
fn shown_lines_are_cut_and_crlf_files_match_lf_ones() {
    let fx = Fixture::new();
    // Control characters are left out of the shown text, a tab is kept.
    let ctl = Fixture::new();
    ctl.files.set("ctl.txt", "a\u{1b}[31m\tb\u{7}\n");
    assert_eq!(ctl.add("ctl.txt", 1, 1, "c").unwrap()[0].code, ["a[31m\tb"]);
    let wide = "x".repeat(QUOTE_CHARS + 50);
    fx.files
        .set("a.txt", &format!("{wide}\r\nsecond line here\r\n"));
    let added = fx.add("a.txt", 1, 1, "wide").unwrap();
    assert_eq!(added[0].code, ["x".repeat(QUOTE_CHARS)]);
    assert_eq!(added[0].after, ["second line here"]);
    // The same text with LF endings, a line above: the same code.
    fx.files
        .set("a.txt", &format!("top\n{wide}\nsecond line here\n"));
    assert_eq!(fx.places(), [(2, 2, false)]);
    // An empty file has no line to comment on.
    fx.files.set("empty", "");
    assert_eq!(
        fx.add("empty", 1, 1, "x").unwrap_err().to_string(),
        "empty has no line 1 (it has 0)"
    );
}

#[test]
fn a_full_store_refuses_a_change_but_still_lists() {
    let fx = Fixture::with_limits(1500, 3);
    fx.files.set("a.rs", &text(&numbered(10)));
    fx.add("a.rs", 2, 2, "fits").unwrap();
    let err = fx.add("a.rs", 3, 3, &"y".repeat(1000)).unwrap_err();
    assert_eq!(err.to_string(), "comments.json would be over 1500 bytes");
    // Moves that cannot be saved (here the save's temporary file is taken) are still answered.
    let saved = std::fs::read_to_string(fx.store()).unwrap();
    std::fs::create_dir_all(fx.tmp.path().join("hive/comments.tmp/x")).unwrap();
    let mut lines = numbered(10);
    lines.splice(0..0, (0..2).map(|i| format!("let more_{i} = {i};")));
    fx.files.set("a.rs", &text(&lines));
    assert_eq!(fx.places(), [(4, 4, false)]);
    assert_eq!(std::fs::read_to_string(fx.store()).unwrap(), saved);
}

#[test]
fn a_comment_found_nowhere_in_its_kept_hashes_is_outdated() {
    let fx = Fixture::new();
    fx.files.set("a.rs", &text(&numbered(4)));
    fx.add("a.rs", 2, 2, "x").unwrap();
    // A store whose anchor cannot be read (edited by hand).
    let saved = std::fs::read_to_string(fx.store()).unwrap();
    let packed = anchor::pack(&[anchor::line_hash(b"let line_2 = 2;")]);
    std::fs::write(
        fx.store(),
        saved.replace(&format!("\"hashes\":\"{packed}\""), "\"hashes\":\"!\""),
    )
    .unwrap();
    fx.files.set("a.rs", &text(&numbered(5)));
    assert_eq!(fx.places(), [(2, 2, true)]);
}

#[test]
fn the_author_is_the_user_without_control_characters() {
    assert_eq!(author_from(Some("ana".into())), "ana");
    assert_eq!(author_from(Some(" b\u{1b}[31mob\n ".into())), "b[31mob");
    assert_eq!(author_from(Some("\n".into())), "you");
    assert_eq!(author_from(None), "you");
    assert_eq!(author_from(Some("z".repeat(100))).len(), AUTHOR_CHARS);
    let user = std::env::var("USER").or(std::env::var("USERNAME"));
    let login = author_from(user.ok());
    assert_eq!(author(), Author { login, name: None });
}

#[test]
fn a_person_is_their_login_and_display_name_cleaned() {
    let named = |name: &str| Some(name.to_owned());
    assert_eq!(
        Author::person("bob", " Bob\u{1b} B. "),
        Author {
            login: "bob".into(),
            name: named("Bob B."),
        }
    );
    // No display name, or nothing left of it: the login is shown.
    for display in ["", "  ", "\n\u{7}"] {
        let author = Author::person("bob", display);
        assert_eq!(author.name, None, "{display:?}");
    }
    assert_eq!(Author::person("", "x").login, "you");
    assert_eq!(AUTHOR_CHARS, 40);
    let long = Author::person("bob", &"é".repeat(100));
    assert_eq!(long.name.unwrap().chars().count(), AUTHOR_CHARS);
}

#[test]
fn a_comment_stored_before_display_names_shows_its_login() {
    let fx = Fixture::new();
    fx.files.set("a.rs", "x\n");
    // As 27.3 wrote it: no `author_name`.
    let stored = serde_json::json!({ fx.worktree.clone(): {
        "next": 1,
        "comments": [{
            "id": 1, "file": "a.rs", "from": 1, "to": 1, "body": "old", "code": ["x"],
            "before": [], "after": [], "author": "ana", "ms": 5, "resolved": false,
            "outdated": false, "hashes": "", "above": "", "below": "",
        }],
        "files": {},
    }});
    std::fs::create_dir_all(fx.store().parent().unwrap()).unwrap();
    std::fs::write(fx.store(), stored.to_string()).unwrap();
    let listed = fx.list();
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (listed[0].author.as_str(), listed[0].author_name.as_deref()),
        ("ana", None)
    );
    assert_eq!(listed[0].shown_author(), "ana");
}

#[test]
fn the_author_s_display_name_is_kept_and_old_comments_keep_theirs() {
    let fx = Fixture::new();
    fx.files.set("a.rs", &text(&numbered(3)));
    fx.add("a.rs", 1, 1, "old").unwrap();
    let request = Request::Add {
        file: "a.rs".into(),
        lines: (2, 2),
        body: "new".into(),
        author: Author::person("bob", "Bob"),
        ms: 43,
    };
    let listed = fx.handle(request).unwrap();
    let shown: Vec<(&str, Option<&str>, &str)> = listed
        .iter()
        .map(|c| {
            (
                c.author.as_str(),
                c.author_name.as_deref(),
                c.shown_author(),
            )
        })
        .collect();
    assert_eq!(shown, [("ana", None, "ana"), ("bob", Some("Bob"), "Bob")]);
    // A file written before display names (no `author_name`) reads back with the login shown.
    let kept = std::fs::read_to_string(fx.store()).unwrap();
    assert_eq!(kept.matches("author_name").count(), 1, "{kept}");
    let again = Comments::new(fx.store());
    let read = |file: &str| fx.files.read(file);
    let listed = again.handle(&fx.worktree, &read, Request::List).unwrap();
    assert_eq!(listed[0].shown_author(), "ana");
    assert_eq!(listed[1].shown_author(), "Bob");
}

#[test]
fn files_are_read_inside_the_worktree_only() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("a.rs"), "a\n").unwrap();
    assert_eq!(
        read_file(tmp.path(), "a.rs").unwrap(),
        Some(b"a\n".to_vec())
    );
    assert_eq!(read_file(tmp.path(), "none").unwrap(), None);
    assert!(read_file(tmp.path(), "../x").is_err());
    std::fs::write(tmp.path().join("big"), vec![b'x'; READ_LIMIT as usize + 1]).unwrap();
    assert!(read_file(tmp.path(), "big").is_err());
    // A link out of the worktree, and a FIFO, are refused (without blocking).
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("secret"), "s\n").unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(outside.path().join("secret"), tmp.path().join("link")).unwrap();
        assert!(read_file(tmp.path(), "link").is_err());
        let fifo = tmp.path().join("fifo");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap();
        assert!(made.success());
        assert!(read_file(tmp.path(), "fifo").is_err());
    }
}

#[test]
fn an_unchanged_file_is_not_searched_again() {
    let fx = Fixture::new();
    fx.files.set("a.rs", &text(&numbered(5)));
    fx.add("a.rs", 2, 2, "x").unwrap();
    // Marked outdated by hand: the file did not change, so nothing looks for it again.
    let saved = std::fs::read_to_string(fx.store()).unwrap();
    let edited = saved.replace("\"outdated\":false", "\"outdated\":true");
    std::fs::write(fx.store(), edited).unwrap();
    assert_eq!(fx.places(), [(2, 2, true)]);
    // Once it changes, it is.
    fx.files
        .set("a.rs", &format!("top\n{}", text(&numbered(5))));
    assert_eq!(fx.places(), [(3, 3, false)]);
}

#[test]
fn one_request_reads_so_many_bytes_of_files() {
    let mut fx = Fixture::new();
    let lines = numbered(5);
    fx.files.set("a.rs", &text(&lines));
    fx.files.set("b.rs", &text(&lines));
    fx.add("a.rs", 2, 2, "a").unwrap();
    fx.add("b.rs", 2, 2, "b").unwrap();
    let moved = format!("top\n{}", text(&lines));
    fx.files.set("a.rs", &moved);
    fx.files.set("b.rs", &moved);
    // `a.rs` is read first, and uses the whole budget: `b.rs` waits for the next request.
    fx.comments.budget = moved.len() as u64;
    assert_eq!(fx.places(), [(3, 3, false), (2, 2, false)]);
    fx.comments.budget = READ_BUDGET;
    assert_eq!(fx.places(), [(3, 3, false), (3, 3, false)]);
}

#[test]
fn comments_too_long_to_list_are_refused() {
    let mut fx = Fixture::new();
    fx.files.set("a.rs", &text(&numbered(5)));
    let listed = fx.add("a.rs", 2, 2, "x").unwrap();
    let size = serde_json::to_vec(&listed).unwrap().len();
    fx.comments.list_limit = size;
    assert_eq!(fx.list(), listed);
    fx.comments.list_limit = size - 1;
    let err = fx.handle(Request::List).unwrap_err();
    assert_eq!(
        err.to_string(),
        "the comments are too long to list: delete some"
    );
    assert_eq!((READ_BUDGET, LIST_LIMIT), (64 << 20, 3 << 20));
}

#[test]
fn only_its_author_edits_a_comment_and_its_author_or_the_owner_deletes_it() {
    let fx = Fixture::new();
    fx.files.set("a.rs", &text(&numbered(5)));
    fx.add("a.rs", 1, 1, "one").unwrap();
    fx.add("a.rs", 2, 2, "two").unwrap();
    let bob = Asking {
        login: "bob".into(),
        owner: false,
        also: None,
    };
    let owner = Asking {
        login: "alice".into(),
        owner: true,
        also: None,
    };
    let edit = |id, body: &str, by: &Asking| {
        fx.handle(Request::Edit {
            id,
            body: body.to_owned(),
            by: by.clone(),
            ms: 77,
        })
    };
    let refused = |result: io::Result<Vec<ReviewComment>>| result.unwrap_err().to_string();
    // Its author edits it, trimmed; its place, author and time stay.
    let edited = edit(1, " one, again \n", &ana()).unwrap();
    assert_eq!(edited[0].body, "one, again");
    assert_eq!((edited[0].from, edited[0].ms), (1, 42));
    assert_eq!(edited[0].author, "ana");
    // It says when it was edited; the same text again changes nothing.
    assert_eq!(edited[0].edited, Some(77));
    let read = |file: &str| fx.files.read(file);
    let same = Request::Edit {
        id: 1,
        body: "one, again".into(),
        by: ana(),
        ms: 99,
    };
    let (same, changed) = fx
        .comments
        .handle_changed(&fx.worktree, &read, same)
        .unwrap();
    assert_eq!((same[0].edited, changed), (Some(77), false));
    // The owner's comments of before 29.17, under another login, are still theirs to edit.
    let before = Asking {
        login: "alice".into(),
        owner: true,
        also: Some("ana".into()),
    };
    assert!(before.may_edit(&same[0]));
    // Not someone else, not even the owner; nor empty, too long, or gone.
    assert_eq!(refused(edit(1, "x", &bob)), "only its author may edit it");
    assert_eq!(refused(edit(1, "x", &owner)), "only its author may edit it");
    assert_eq!(refused(edit(1, "  ", &ana())), "a comment needs some text");
    let long = "x".repeat(BODY_MOST + 1);
    assert_eq!(
        refused(edit(1, &long, &ana())),
        format!("a comment is at most {BODY_MOST} characters")
    );
    assert_eq!(refused(edit(9, "x", &ana())), "it was deleted");
    assert_eq!(fx.list()[0].body, "one, again");
    // Bob may not delete Ana's; the owner may, and Ana hers.
    let delete = |id, by: &Asking| fx.handle(Request::Delete { id, by: by.clone() });
    assert_eq!(
        refused(delete(1, &bob)),
        "only its author or the owner may delete it"
    );
    assert_eq!(fx.list().len(), 2);
    assert_eq!(delete(1, &owner).unwrap().len(), 1);
    assert!(delete(2, &ana()).unwrap().is_empty());
}

#[test]
fn each_asker_is_told_what_it_may_do_to_each_comment() {
    let fx = Fixture::new();
    fx.files.set("a.rs", &text(&numbered(5)));
    let mut comments = fx.add("a.rs", 1, 1, "one").unwrap();
    let rights = |by: Asking, comments: &mut Vec<ReviewComment>| {
        by.rights(comments);
        (comments[0].can_edit, comments[0].can_delete)
    };
    assert_eq!(rights(ana(), &mut comments), (true, true));
    let bob = Asking {
        login: "bob".into(),
        owner: false,
        also: None,
    };
    assert_eq!(rights(bob, &mut comments), (false, false));
    let owner = Asking {
        login: "alice".into(),
        owner: true,
        also: None,
    };
    assert_eq!(rights(owner, &mut comments), (false, true));
    // Never kept: what is saved has neither.
    let saved = std::fs::read_to_string(fx.store()).unwrap();
    assert!(!saved.contains("can_"), "{saved}");
}

#[test]
fn a_request_that_changes_nothing_says_so() {
    let fx = Fixture::new();
    fx.files.set("a.rs", &text(&numbered(5)));
    fx.add("a.rs", 1, 1, "one").unwrap();
    let read = |file: &str| fx.files.read(file);
    let handle = |request| {
        fx.comments
            .handle_changed(&fx.worktree, &read, request)
            .unwrap()
            .1
    };
    assert!(!handle(Request::Delete { id: 9, by: ana() }));
    assert!(!handle(Request::Resolve {
        id: 9,
        resolved: true,
        by: ana(),
    }));
    assert!(!handle(Request::List));
    assert!(handle(Request::Resolve {
        id: 1,
        resolved: true,
        by: ana(),
    }));
    assert!(handle(Request::Delete { id: 1, by: ana() }));
}

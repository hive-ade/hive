use std::path::PathBuf;

use super::*;

const TOTAL: &str =
    "fn total(items: &[Item]) -> u32 {\n    items.iter().map(Item::price).sum()\n}\n";
const LOAD: &str = "fn load(from: &Path) -> Vec<Item> {\n    read(from).unwrap_or_default()\n}\n";

/// A repository of its own, its first commit holding `files`.
struct Repo {
    _tmp: tempfile::TempDir,
    top: PathBuf,
    root: PathBuf,
}

impl Repo {
    fn new(files: &[(&str, &str)]) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let top = paths::canonical(tmp.path()).unwrap();
        let root = top.join("r");
        std::fs::create_dir(&root).unwrap();
        let repo = Self {
            _tmp: tmp,
            top,
            root,
        };
        repo.git(&["init", "-q", "-b", "main"]);
        for (path, text) in files {
            repo.write(path, text);
        }
        repo.commit();
        repo
    }

    fn git(&self, args: &[&str]) {
        let identity = ["-c", "user.name=t", "-c", "user.email=t@t"];
        let args = [&identity[..], args].concat();
        git::output(&self.root, &args, &[0]).unwrap();
    }

    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", "c"]);
    }

    fn write(&self, path: &str, text: impl AsRef<[u8]>) {
        let path = self.root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn against(&self) -> Against {
        Against {
            dir: self.root.clone(),
            ..Against::default()
        }
    }

    /// What moved from or to `path` since `HEAD`.
    fn ends(&self, path: &str) -> Ends {
        moved(&self.against(), path, &MOST, &|| {}).unwrap()
    }

    fn blocks(&self, path: &str) -> Vec<String> {
        shown(&self.ends(path).blocks)
    }
}

/// [`MOST`], but for the bytes read.
fn within(bytes: u64) -> Most {
    Most { bytes, ..MOST }
}

/// Blocks as `<side> <line>+<lines> <other path>:<its line>`, the old path in brackets.
fn shown(blocks: &[MovedBlock]) -> Vec<String> {
    let block = |b: &MovedBlock| {
        let side = match b.side {
            LineSide::Base => "to",
            LineSide::Worktree => "from",
        };
        let old = b.other.old_path.as_ref();
        let old = old.map(|old| format!(" ({old})")).unwrap_or_default();
        let changed = if b.changed { " ~" } else { "" };
        let other = &b.other;
        format!(
            "{}+{} {side} {}:{}{old}{changed}",
            b.line, b.lines, other.path, other.line
        )
    };
    blocks.iter().map(block).collect()
}

#[test]
fn a_block_moved_to_an_untracked_file_is_told_at_both_ends() {
    let repo = Repo::new(&[("src/a.rs", &format!("{LOAD}\n{TOTAL}"))]);
    repo.write("src/a.rs", LOAD);
    let new = format!("mod a;\n{TOTAL}");
    repo.write("src/price/b.rs", &new);
    let left = repo.ends("src/a.rs");
    assert_eq!(shown(&left.blocks), ["5+3 to src/price/b.rs:2"]);
    // The texts they are in, as `open_file` names them.
    assert_eq!(left.version, Some(file::version(LOAD.as_bytes())));
    let old = format!("{LOAD}\n{TOTAL}");
    assert_eq!(left.base_version, Some(file::version(old.as_bytes())));
    let came = repo.ends("src/price/b.rs");
    assert_eq!(shown(&came.blocks), ["2+3 from src/a.rs:5"]);
    assert_eq!(came.version, Some(file::version(new.as_bytes())));
    assert_eq!(came.base_version, None);
    // A file that did not change, or is not there, has none, and no text to go by.
    assert_eq!(repo.ends("src/none.rs"), Ends::default());
}

#[test]
fn a_block_moved_in_its_file_is_told_twice_by_line() {
    let repo = Repo::new(&[("a.rs", &format!("{TOTAL}\n{LOAD}\n{LOAD}"))]);
    repo.write("a.rs", format!("{LOAD}\n{LOAD}\n  {TOTAL}"));
    assert_eq!(
        repo.blocks("a.rs"),
        ["1+3 to a.rs:9 ~", "9+3 from a.rs:1 ~"]
    );
}

#[test]
fn of_two_blocks_at_a_line_the_one_that_came_is_first() {
    let lets = "let first_value = 1;\nlet second_value = 2;\nlet third_value = 3;\n";
    let repo = Repo::new(&[("a.rs", TOTAL), ("b.rs", lets)]);
    repo.write("a.rs", lets);
    repo.write("b.rs", TOTAL);
    assert_eq!(repo.blocks("a.rs"), ["1+3 from b.rs:1", "1+3 to b.rs:1"]);
}

#[test]
fn a_changed_file_too_large_to_look_in_is_counted_but_not_one_that_is_no_text() {
    let limit = TEXT_LIMIT as usize;
    let most = "x".repeat(limit);
    let more = "x".repeat(limit + 1);
    let zeros = "\0".repeat(limit + 1);
    let olds = ["was", "gone", "image"].map(|path| (path, &*more));
    let repo = Repo::new(&[&olds[..], &[("a.rs", TOTAL), ("at", &most)]].concat());
    repo.write("a.rs", "");
    let count = || repo.ends("a.rs").too_large;
    assert_eq!(count(), 0);
    // As large as is read, on both sides.
    repo.write("at", &most[1..]);
    repo.write("new-at", &most);
    assert_eq!(count(), 0);
    repo.write("new", &more);
    assert_eq!(count(), 1);
    // Large at the base only: changed since, or gone.
    repo.write("was", "small");
    assert_eq!(count(), 2);
    std::fs::remove_file(repo.root.join("gone")).unwrap();
    assert_eq!(count(), 3);
    // No text, by its first bytes; nor is a generated one counted.
    repo.write("image", &zeros);
    repo.write("new-image", &zeros);
    repo.write("yarn.lock", &more);
    assert_eq!(count(), 3);
    // Told, and still looked in the rest.
    repo.write("b.rs", TOTAL);
    let ends = repo.ends("a.rs");
    assert_eq!(
        (shown(&ends.blocks), ends.too_large),
        (vec!["1+3 to b.rs:1".to_owned()], 3)
    );
}

#[test]
fn a_renamed_file_names_the_path_its_lines_were_at() {
    let body: String = (0..40).map(|i| format!("let line_{i} = {i};\n")).collect();
    let repo = Repo::new(&[("old.rs", &format!("{TOTAL}{body}"))]);
    repo.git(&["mv", "old.rs", "new.rs"]);
    repo.write("new.rs", &body);
    repo.write("b.rs", TOTAL);
    assert_eq!(repo.blocks("b.rs"), ["1+3 from new.rs:1 (old.rs)"]);
    // Where they went has its path of now alone.
    assert_eq!(repo.blocks("new.rs"), ["1+3 to b.rs:1"]);
    // A file only renamed has nothing in it that moved, and is not read.
    repo.git(&["mv", "-f", "new.rs", "same.rs"]);
    repo.write("same.rs", format!("{TOTAL}{body}"));
    repo.git(&["add", "-A"]);
    assert_eq!(repo.ends("same.rs"), Ends::default());
}

#[test]
fn a_deleted_file_is_an_end_and_one_there_again_is_read_once() {
    let repo = Repo::new(&[("a.rs", TOTAL), ("b.rs", LOAD)]);
    std::fs::remove_file(repo.root.join("a.rs")).unwrap();
    repo.write("c.rs", TOTAL);
    let gone = repo.ends("a.rs");
    assert_eq!(shown(&gone.blocks), ["1+3 to c.rs:1"]);
    assert_eq!(
        (gone.version.is_some(), gone.base_version.is_some()),
        (false, true)
    );
    // Deleted in the index and written again, git lists it twice.
    repo.git(&["rm", "-q", "--cached", "b.rs"]);
    repo.write("b.rs", "other\n");
    repo.write("c.rs", format!("{TOTAL}{LOAD}"));
    assert_eq!(repo.blocks("c.rs"), ["1+3 from a.rs:1", "4+3 from b.rs:1"]);
    assert_eq!(repo.blocks("b.rs"), ["1+3 to c.rs:4"]);
}

#[test]
fn what_the_diff_shows_no_text_of_is_no_end() {
    let long = "0123456789\n".repeat(TEXT_LIMIT as usize / 11 + 1);
    let both = format!("{TOTAL}{LOAD}");
    let repo = Repo::new(&[("a.rs", &both), ("was-large", &format!("{TOTAL}{long}"))]);
    repo.write("a.rs", "");
    repo.write("Cargo.lock", TOTAL);
    repo.write("large", format!("{TOTAL}{long}"));
    repo.write("was-large", TOTAL);
    repo.write("binary", format!("{TOTAL}\0"));
    repo.write("cr", TOTAL.replace("\n", "\n\r"));
    #[cfg(unix)]
    std::os::unix::fs::symlink("a.rs", repo.root.join("link")).unwrap();
    assert_eq!(repo.blocks("a.rs"), Vec::<String>::new());
    assert_eq!(repo.ends("large"), Ends::default());
    assert_eq!(repo.ends("Cargo.lock"), Ends::default());
    // The rest is still looked in.
    repo.write("b.rs", LOAD);
    assert_eq!(repo.blocks("a.rs"), ["4+3 to b.rs:1"]);
}

#[test]
#[cfg(unix)]
fn a_file_that_a_link_replaced_did_not_move() {
    let repo = Repo::new(&[("a.rs", TOTAL)]);
    std::fs::remove_file(repo.root.join("a.rs")).unwrap();
    repo.write("b.rs", TOTAL);
    // Gone, its lines are at `b.rs`; a link there, nothing says what became of it.
    assert_eq!(repo.blocks("b.rs"), ["1+3 from a.rs:1"]);
    assert_eq!(repo.blocks("a.rs"), ["1+3 to b.rs:1"]);
    std::os::unix::fs::symlink("b.rs", repo.root.join("a.rs")).unwrap();
    assert_eq!(repo.blocks("b.rs"), Vec::<String>::new());
    assert_eq!(repo.ends("a.rs"), Ends::default());
}

#[test]
fn text_is_what_the_app_counts_the_lines_of() {
    for text in ["", "a", "a\r\nb\r\n", "\n\n", "é\n"] {
        assert!(is_text(text.as_bytes()), "{text:?}");
    }
    let far = [&[b'a'; BINARY_PROBE][..], b"\0"].concat();
    assert!(is_text(&far));
    for bytes in [
        &b"a\0b"[..],
        b"a\rb\n",
        b"a\r\r\n",
        b"a\n\r",
        b"\r",
        b"\xff\n",
        &far[1..],
    ] {
        assert!(!is_text(bytes), "{bytes:?}");
    }
}

#[test]
fn an_unmerged_file_a_link_and_a_copy_have_no_lines_of_their_own() {
    let was = |path: &str, blob: Option<&str>, moved| Was {
        path: path.into(),
        blob: blob.map(Into::into),
        moved,
    };
    let kept = |path: &[u8], status, was: Option<&Was>| {
        changed(path, status, was).map(|file| (file.path, file.old_path, file.blob))
    };
    use FileStatus::{Added, Deleted, Modified, Renamed, Untracked};
    let some = |path: &str, old: Option<&str>, blob: Option<&str>| {
        Some((path.to_owned(), old.map(Into::into), blob.map(Into::into)))
    };
    assert_eq!(kept(b"a", Untracked, None), some("a", None, None));
    assert_eq!(kept(b"a", Added, None), some("a", None, None));
    for status in [Modified, Deleted, Renamed] {
        assert_eq!(kept(b"a", status, None), None);
    }
    let here = was("a", Some("1"), false);
    assert_eq!(
        kept(b"a", Modified, Some(&here)),
        some("a", None, Some("1"))
    );
    assert_eq!(
        kept(b"b", Renamed, Some(&here)),
        some("b", Some("a"), Some("1"))
    );
    assert_eq!(kept(b"b", Renamed, Some(&was("a", Some("1"), true))), None);
    assert_eq!(kept(b"a", Modified, Some(&was("a", None, false))), None);
    assert_eq!(kept(b"\xff", Untracked, None), None);
}

#[test]
fn past_a_bound_it_says_so_and_looks_no_further() {
    let error = |repo: &Repo, bytes| {
        let went_on = || panic!("it went on");
        let looked = moved(&repo.against(), "a.rs", &within(bytes), &went_on);
        looked.unwrap_err().to_string()
    };
    let repo = Repo::new(&[("a.rs", TOTAL)]);
    let size = TOTAL.len() as u64;
    repo.write("a.rs", "x\n");
    repo.write("b.rs", TOTAL);
    // Both sides of both files: `size` was there, `size` and two bytes are.
    let ends = moved(&repo.against(), "a.rs", &within(2 * size + 2), &|| {}).unwrap();
    assert_eq!(ends.blocks.len(), 1);
    assert_eq!(error(&repo, 2 * size + 1), TOO_MUCH_TEXT);
    assert_eq!(error(&repo, size - 1), TOO_MUCH_TEXT);
    // All of it on the old side.
    repo.write("a.rs", "");
    std::fs::remove_file(repo.root.join("b.rs")).unwrap();
    let ends = moved(&repo.against(), "a.rs", &within(size), &|| {}).unwrap();
    assert_eq!(ends.version, Some(file::version(b"")));
    repo.write("a.rs", "x\n");
    repo.write("b.rs", TOTAL);
    for i in 0..FILES - 2 {
        repo.write(&format!("n/{i}"), "");
    }
    assert_eq!(repo.blocks("a.rs").len(), 1);
    // A generated one is not counted.
    repo.write("yarn.lock", "");
    assert_eq!(repo.blocks("a.rs").len(), 1);
    repo.write("n/more", "");
    assert_eq!(error(&repo, MOST.bytes), TOO_MANY_FILES);
}

#[test]
fn an_answer_too_long_to_send_is_none() {
    let deep = format!("{}/b.rs", ["d".repeat(200).as_str(); 3].join("/"));
    let block = |i: usize| format!("the first line {i}\nthe second line {i}\nthe third {i}\n");
    let blocks = MOST.answer / deep.len();
    let old: String = (0..blocks).map(block).collect();
    let new: String = (0..blocks).map(|i| format!("{i}\n{}", block(i))).collect();
    let repo = Repo::new(&[("a.rs", &old)]);
    repo.write("a.rs", "");
    repo.write(&deep, new);
    let looked = moved(&repo.against(), "a.rs", &MOST, &|| {});
    assert_eq!(looked.unwrap_err().to_string(), TOO_MANY_BLOCKS);
    // To the byte.
    let block = moved(&repo.against(), &deep, &MOST, &|| {}).unwrap().blocks;
    let json = serde_json::to_vec(&block).unwrap().len();
    let looked = |answer| {
        let most = Most { answer, ..MOST };
        moved(&repo.against(), &deep, &most, &|| {}).map_err(|err| err.to_string())
    };
    assert_eq!(looked(json).unwrap().blocks, block);
    assert_eq!(looked(json - 1).unwrap_err(), TOO_MANY_BLOCKS);
    // The other end's name is short: it fits.
    assert_eq!(repo.ends(&deep).blocks.len(), blocks);
}

#[test]
fn another_file_written_meanwhile_is_no_end_any_more() {
    let repo = Repo::new(&[("a.rs", &format!("{TOTAL}{LOAD}"))]);
    repo.write("a.rs", "");
    repo.write("b.rs", TOTAL);
    repo.write("c.rs", LOAD);
    let after = |path: &str, written: &str| {
        let write = || repo.write(written, "x\nother lines\n");
        shown(&moved(&repo.against(), path, &MOST, &write).unwrap().blocks)
    };
    assert_eq!(after("a.rs", "b.rs"), ["4+3 to c.rs:1"]);
    // The file asked itself: the app tells by its version.
    assert_eq!(after("c.rs", "c.rs"), ["1+3 from a.rs:4"]);
    // Gone, or there again.
    repo.write("c.rs", LOAD);
    let gone = || std::fs::remove_file(repo.root.join("c.rs")).unwrap();
    assert_eq!(
        moved(&repo.against(), "a.rs", &MOST, &gone).unwrap().blocks,
        []
    );
}

/// The answer to `get_moved` for `path` of the repository, followed, against `base`.
fn asked(repo: &Repo, snapshots: &Snapshots, path: &str, base: &DiffBase) -> Control {
    let projects = Projects::load(repo.top.join("projects.json"), &repo.top.join("none"));
    let worktree = repo.root.display().to_string();
    projects.add(&worktree).unwrap();
    let asked = (worktree, path.to_owned());
    answer(&projects, snapshots, asked, base)
}

#[test]
fn the_answer_is_against_the_base_asked_for() {
    let repo = Repo::new(&[("a.rs", &format!("{TOTAL}{LOAD}"))]);
    let first = git::output(&repo.root, &["rev-parse", "HEAD"], &[0]).unwrap();
    let first = String::from_utf8(first).unwrap().trim().to_owned();
    // `total` moved and was committed; then a turn began and moved `load`.
    repo.write("a.rs", LOAD);
    repo.write("b.rs", TOTAL);
    repo.commit();
    let snapshots = Snapshots::new(repo.top.join("snapshots"));
    let path = repo.root.display().to_string();
    snapshots.take(&repo.root, &path, "s1", 7).unwrap();
    repo.write("a.rs", "");
    repo.write("c.rs", LOAD);
    let blocks = |base: &DiffBase| match asked(&repo, &snapshots, "a.rs", base) {
        Control::Moved {
            blocks,
            error: None,
            worktree,
            path: file,
            base: of,
            version,
            base_version,
            too_large: 0,
        } => {
            assert_eq!((worktree, &*file, &of), (path.clone(), "a.rs", base));
            assert_eq!(version, Some(file::version(b"")));
            assert!(base_version.is_some());
            shown(&blocks)
        }
        other => panic!("{other:?}"),
    };
    let load = ["1+3 to c.rs:1"];
    assert_eq!(blocks(&DiffBase::Head), load);
    let turn = |session: &str| DiffBase::Turn {
        session: session.into(),
    };
    assert_eq!(blocks(&turn("s1")), load);
    let commit = DiffBase::Commit { id: first };
    let both = ["1+3 to b.rs:1", "4+3 to c.rs:1"];
    assert_eq!(blocks(&commit), both);
    // A turn that is not kept is `HEAD`, as the list's.
    assert_eq!(blocks(&turn("gone")), load);
}

#[test]
fn a_turn_whose_snapshot_is_gone_is_read_against_head() {
    let repo = Repo::new(&[("a.rs", TOTAL)]);
    let snapshots = Snapshots::new(repo.top.join("snapshots"));
    let path = repo.root.display().to_string();
    snapshots.take(&repo.root, &path, "s1", 7).unwrap();
    let since = snapshots.since(&repo.root, &path, "s1").unwrap();
    std::fs::remove_dir_all(repo.top.join("snapshots")).unwrap();
    repo.write("a.rs", "");
    repo.write("b.rs", TOTAL);
    let against = Against {
        since: Some(since),
        ..repo.against()
    };
    let ends = moved(&against, "a.rs", &MOST, &|| {}).unwrap();
    assert_eq!(shown(&ends.blocks), ["1+3 to b.rs:1"]);
}

#[test]
fn a_worktree_not_followed_is_an_error() {
    let repo = Repo::new(&[("a.rs", TOTAL)]);
    let snapshots = Snapshots::new(repo.top.join("snapshots"));
    let projects = Projects::load(repo.top.join("projects.json"), &repo.top.join("none"));
    let asked = ("/nowhere".to_owned(), "a.rs".to_owned());
    let told = answer(&projects, &snapshots, asked, &DiffBase::Head);
    let Control::Moved { error, blocks, .. } = told else {
        panic!("{told:?}")
    };
    assert!(error.is_some() && blocks.is_empty(), "{error:?}");
}

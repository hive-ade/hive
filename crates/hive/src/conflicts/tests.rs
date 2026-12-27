use super::*;

#[cfg(unix)]
mod repositories;

#[test]
fn the_planner_pairs_sides_that_share_a_file_the_main_branch_first() {
    let set = |files: &[&str]| -> BTreeSet<Vec<u8>> {
        files.iter().map(|f| f.as_bytes().to_vec()).collect()
    };
    let none = set(&[]);
    let files = [
        &["a", "d/x"][..],
        &["b"],
        &["d", "b"],
        &["ab"],
        &["a"],
        &["a"],
    ]
    .map(set);
    let side = |commit, base, files| Candidate {
        commit,
        base,
        files,
    };
    let sides = [
        side("m", "m", &none),
        side("1", "m", &files[0]),
        side("2", "old", &files[1]),
        side("3", "m", &files[2]),
        side("4", "old", &files[3]),
        // Two worktrees on one commit.
        side("5", "m", &files[4]),
        side("5", "m", &files[5]),
        // Nothing changed since it left.
        side("old", "old", &none),
    ];
    let expected = [(0, 2), (0, 4), (1, 3), (1, 5), (1, 6), (2, 3)];
    assert_eq!(suspects(&sides), expected);
    assert_eq!(suspects(&[]), []);
    assert_eq!(plan(&expected, |pair| pair == (0, 2), 2), [(0, 4), (1, 3)]);
    assert_eq!(plan(&expected, |_| true, 9), []);
    // A file and a folder of that name, either way round; a name's start is not its folder.
    assert!(share(&set(&["d/e/f"]), &set(&["d"])) && share(&set(&["d/e"]), &set(&["d/e/f"])));
    assert!(!share(&set(&["de/f"]), &set(&["d", "e"])));
}

#[test]
fn a_merges_exit_and_output_are_read_as_git_documents_them() {
    let id = "0123456789012345678901234567890123456789";
    let out = |rest: &str| format!("{id}\0{rest}").into_bytes();
    let of = |code, rest| merged(code, &out(rest));
    assert_eq!(of(Some(0), ""), Merge::Clean);
    let files = vec![b"a\n".to_vec(), b"b c".to_vec()];
    assert_eq!(of(Some(1), "b c\0a\n\0"), Merge::Conflict(files));
    assert_eq!(of(Some(1), ""), Merge::Conflict(Vec::new()));
    for failed in [
        of(Some(128), "a\0"),
        of(None, ""),
        merged(Some(1), b""),
        merged(Some(0), b""),
        merged(Some(1), b"a\0b\0"),
    ] {
        assert_eq!(failed, Merge::Failed);
    }
}

#[test]
fn versions_of_git_and_the_rest_after_a_run() {
    assert_eq!(version(b"git version 2.39.5 (Apple Git-154)\n"), (2, 39));
    assert_eq!(version(b"git version 2.38.0.windows.1\n"), (2, 38));
    assert_eq!(version(b"git version 3.0"), (3, 0));
    for odd in [&b""[..], b"git", b"git version x.y"] {
        assert_eq!(version(odd), (0, 0));
    }
    let secs = Duration::from_secs;
    assert_eq!(rest(Duration::ZERO), secs(5));
    assert_eq!(rest(secs(2)), secs(18));
}

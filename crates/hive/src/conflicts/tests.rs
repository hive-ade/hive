use super::diff::*;
use super::run::*;
use super::*;
use std::time::SystemTime;

#[cfg(unix)]
mod repositories;

/// What a side changed: `+` a file added, `-` one deleted, else one edited; each of 10 bytes, or
/// the size after an `=`.
fn diff(files: &[&str]) -> Diff {
    let change = |file: &&str| {
        let (file, size) = file.split_once('=').unwrap_or((file, "10"));
        let size = Some(size.parse().unwrap());
        let path = file.trim_start_matches(['+', '-']);
        let (was, now) = match file.as_bytes()[0] {
            b'+' => (None, size),
            b'-' => (size, None),
            _ => (Some(1), size),
        };
        Change {
            path: path.into(),
            was,
            now,
            read: was.is_none() || now.is_none(),
        }
    };
    Diff::new(files.iter().map(change).collect())
}

#[test]
fn a_diffs_paths_and_folders_are_told_apart() {
    let (folders, path) = prefixes(b"a/bc/d");
    assert_eq!(folders, [hashed(b""), hashed(b"a"), hashed(b"a/bc")]);
    assert_eq!(path, hashed(b"a/bc/d"));
    let names: [&[u8]; 6] = [b"a/bc/d", b"a/bcd", b"a/b/cd", b"abcd", b"a", b""];
    assert_eq!(sorted(names.map(hashed).to_vec()).len(), names.len());
    assert_eq!(sorted(vec![3, 1, 3]), [1, 3]);
    assert!(meet(&[1, 3], &[2, 3]) && meet(&[2, 3, 4], &[4]) && !meet(&[1, 3], &[2]));
    let diff = diff(&["d/x", "+a"]);
    let paths: Vec<&[u8]> = diff.changes.iter().map(|c| &c.path[..]).collect();
    assert_eq!(paths, [b"a", &b"d/x"[..]]);
    assert_eq!(diff.change(b"d/x").unwrap().was, Some(1));
    assert_eq!(diff.change(b"d"), None);
    // The bytes of the names and what goes with them.
    assert_eq!(diff.held(), 4 + 2 * NAME);
}

#[test]
fn a_pair_is_suspected_when_what_they_changed_meets() {
    let may = |one: &[&str], other: &[&str]| {
        let (one, other) = (diff(one), diff(other));
        let may = one.may_conflict(&other);
        assert_eq!(other.may_conflict(&one), may);
        may
    };
    assert!(may(&["a", "b"], &["b"]));
    assert!(!may(&["a"], &["b"]) && !may(&[], &["b"]));
    // A file and a folder of that name; a name's start is not its folder.
    assert!(may(&["+d/e/f"], &["+d"]) && may(&["+d/e/f"], &["+d/e"]));
    assert!(!may(&["de/f"], &["d", "e"]));
    // An edit of the old name of a renamed file.
    assert!(may(&["-old", "+new"], &["old"]));
    // A file added, however deep, in a folder that may be renamed.
    assert!(may(&["-d/x", "+e/x"], &["+d/new"]));
    assert!(may(&["-d/x", "+e/x"], &["+d/deep/new"]));
    // Not renamed: only deleted, or another folder.
    assert!(!may(&["-d/x"], &["+d/new"]));
    assert!(!may(&["-d/x", "+d/y"], &["e/new"]));
}

#[test]
fn a_rename_leaves_whose_change_a_file_is_in_doubt() {
    let old = |one: &[&str], other: &[&str]| diff(one).renamed(&diff(other));
    assert!(old(&["-old", "+new"], &["old"]) && old(&["old"], &["-old"]));
    assert!(!old(&["old", "-x"], &["old", "-y"]));
    // The main branch renamed what the side changed, or a folder it added a file in.
    let strayed = |side: &[&str], main: &[&str]| diff(side).strayed(&diff(main));
    assert!(strayed(&["old"], &["-old", "+new"]));
    assert!(strayed(&["+d/new"], &["-d/x", "+e/x"]));
    assert!(!strayed(&["old", "-gone"], &["old", "gone", "-x", "+y"]));
    let since = |base: &str, files: &[&str], own: &[u64], strayed| Since {
        base: base.into(),
        diff: Arc::new(diff(files)),
        own: own.to_vec(),
        strayed,
        main: None,
    };
    let (a, b) = (
        since("1", &["a"], &[1], false),
        since("2", &["b"], &[2], false),
    );
    assert!(!a.suspects(&b) && a.apart(&b));
    assert!(a.suspects(&since("2", &["a"], &[], false)));
    assert!(a.apart(&since("2", &["a"], &[], false)));
    // From one commit, nothing came from the main branch.
    assert!(!a.apart(&since("1", &["b"], &[], false)));
    assert!(!a.suspects(&since("1", &["b"], &[], true)));
    for doubtful in [
        since("2", &["b"], &[1], false),
        since("2", &["b"], &[], true),
        since("2", &["-a"], &[], false),
    ] {
        assert!(a.suspects(&doubtful) && doubtful.suspects(&a));
        assert!(!a.apart(&doubtful) && !doubtful.apart(&a));
    }
    let renamed = since("1", &["-d/x", "+e/x"], &[], false);
    assert!(!renamed.apart(&since("2", &["+d/y"], &[], false)));
}

#[test]
fn a_merge_weighs_the_files_both_changed_and_those_that_may_be_renamed() {
    let weight = |one: &[&str], other: &[&str]| {
        let (one, other) = (diff(one), diff(other));
        assert_eq!(one.weight(&other), other.weight(&one));
        one.weight(&other)
    };
    // The common one and each side's: 1, 30 and 500.
    assert_eq!(
        weight(&["a=30", "b=9000"], &["a=500", "c=9000"]),
        (500, 531)
    );
    assert_eq!(weight(&["+a=30"], &["+a=20"]), (30, 50));
    // Added files are read only to be the new name of a deleted one.
    assert_eq!(weight(&["+x=9000"], &["-y=9000"]), (0, 0));
    assert_eq!(weight(&["+x=40", "-y=50"], &["z"]), (0, 90));
    let whole = u64::MAX.to_string();
    let huge = ["a=9", &format!("b={whole}")];
    assert_eq!(weight(&huge, &huge), (u64::MAX, u64::MAX));
}

#[test]
fn git_tells_what_changed() {
    let (one, two) = ("1".repeat(40), "2".repeat(40));
    let raw = format!(
        ":100644 100644 {one} {two} M\0a b\0:000000 100755 {none} {two} A\0n\0\
         :100644 000000 {one} {none} D\0g\0:160000 160000 {one} {two} M\0sub\0:odd\0x\0",
        none = "0".repeat(40)
    );
    let found: Vec<_> = listed(raw.as_bytes())
        .iter()
        .map(|f| (f.path, f.was.is_some(), f.now.is_some(), f.link))
        .collect();
    let expected = [
        (&b"a b"[..], true, true, false),
        (b"n", false, true, false),
        (b"g", true, false, false),
        (b"sub", true, true, true),
    ];
    assert_eq!(found, expected);
    let ids = "100644 100644 100644";
    let status = format!(
        "1 .M N... {ids} {one} {one} a b\0? new/x\0? nested/\0! ignored\0\
         1 .D N... 100644 100644 000000 {one} {one} gone\0\
         1 M. N... {ids} {one} {two} staged\0\
         u UU N... 100644 {ids} {one} {two} {two} both ways\0\
         u UD N... 100644 100644 100644 000000 {one} {two} {two} theirs\0\0"
    );
    let found: Vec<_> = uncommitted(status.as_bytes())
        .iter()
        .map(|f| (f.path, f.now))
        .collect();
    let expected = [
        (&b"a b"[..], Now::Changed),
        (b"new/x", Now::Changed),
        (b"gone", Now::Gone),
        (b"staged", Now::Staged),
        (b"both ways", Now::Changed),
        (b"theirs", Now::Gone),
    ];
    assert_eq!(found, expected);
}

#[test]
fn a_merges_exit_and_output_are_read_as_git_documents_them() {
    let id = "0123456789012345678901234567890123456789";
    let of = |code, rest: &str| merged(Some(code), format!("{id}\0{rest}").as_bytes(), 2);
    assert_eq!(of(0, ""), Some(Merge::Clean));
    let files = vec![b"a\n".to_vec(), b"b c".to_vec()];
    assert_eq!(of(1, "b c\0a\n\0"), Some(Merge::Conflict(files.clone(), 2)));
    // The first ones, in order, are kept.
    assert_eq!(of(1, "c\0b c\0a\n\0"), Some(Merge::Conflict(files, 3)));
    assert_eq!(of(1, ""), Some(Merge::Conflict(Vec::new(), 0)));
    // Git printed no tree.
    for (code, out) in [(1, ""), (1, "a\0"), (0, "")] {
        assert_eq!(merged(Some(code), out.as_bytes(), 2), None);
    }
}

#[test]
fn gits_version_is_read_and_a_run_is_followed_by_a_rest() {
    assert_eq!(version(b"git version 2.39.5 (Apple Git-154)\n"), (2, 39));
    assert_eq!(version(b"git version 2.38"), (2, 38));
    assert_eq!(version(b"git version 2.x"), (2, 0));
    assert_eq!(version(b"nothing"), (0, 0));
    assert!((2, 37) < LIMITS.git && (2, 38) >= LIMITS.git);
    // Never more than a tenth of the time, and a little at least.
    assert_eq!(rest(Duration::ZERO), Duration::from_secs(5));
    assert_eq!(rest(Duration::from_secs(1)), Duration::from_secs(9));
    assert_eq!(rest(Duration::MAX), Duration::MAX);
}

#[test]
fn the_room_for_names_is_never_passed() {
    let mut room = Room { used: 5, most: 10 };
    assert!(room.take(0, 5));
    assert_eq!(room.used, 10);
    assert!(!room.take(0, 1));
    assert!(room.take(4, 3));
    assert_eq!(room.used, 9);
    // What did not fit is not counted; what it was to replace is gone.
    assert!(!room.take(2, 4));
    assert_eq!(room.used, 7);
}

#[cfg(unix)]
#[test]
fn only_a_regular_file_of_a_bounded_size_is_copied() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    std::fs::write(at("file"), "1234").unwrap();
    std::os::unix::fs::symlink(at("file"), at("link")).unwrap();
    std::fs::write(at("to"), "longer than it").unwrap();
    let copy = |from: &str, most| copied(&at(from), &at("to"), most);
    for from in ["file", "link"] {
        assert!(copy(from, 4).unwrap());
        assert_eq!(std::fs::read(at("to")).unwrap(), b"1234");
    }
    assert!(copy("file", 3).is_err());
    assert!(!copy("none", 4).unwrap());
    // Nobody ever writes to it.
    nix::unistd::mkfifo(&at("fifo"), nix::sys::stat::Mode::S_IRWXU).unwrap();
    assert!(copy("fifo", 4).is_err());
}

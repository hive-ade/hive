use super::diff::*;
use super::run::*;
use super::*;

#[cfg(unix)]
mod repositories;

/// What a side changed: `+` a file added, `-` one deleted, else one edited; each of 10 bytes, or
/// the size after an `=`, one edited from the size before a `>`, else from one byte.
fn diff(files: &[&str]) -> Diff {
    let change = |file: &&str| {
        let (file, size) = file.split_once('=').unwrap_or((file, "10"));
        let (from, size) = size.split_once('>').unwrap_or(("1", size));
        let size = Some(size.parse().unwrap());
        let path = file.trim_start_matches(['+', '-']);
        let (was, now) = match file.as_bytes()[0] {
            b'+' => (None, size),
            b'-' => (size, None),
            _ => (Some(from.parse().unwrap()), size),
        };
        Change {
            path: path.into(),
            was,
            now,
            read: was.is_none() || now.is_none(),
        }
    };
    Diff::of(files.iter().map(change).collect())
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
    // The bytes of the names and what goes with them: two paths, a folder, and the one of the
    // added file.
    assert_eq!(diff.held(), 4 + 2 * NAME + 4 * HASH);
    let side = Since {
        main: Ok(Some(vec![(b"abc".to_vec(), true)])),
        ..since("1", &["d/x", "+a"], &[1, 2])
    };
    assert_eq!(side.held(), diff.held() + 2 * HASH + 3 + NAME);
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

/// A side that left the main branch at `base` and has the commits `own`.
fn since(base: &str, files: &[&str], own: &[u64]) -> Since {
    Since {
        base: base.into(),
        diff: Arc::new(diff(files)),
        own: own.to_vec(),
        strayed: false,
        main: Ok(None),
    }
}

#[test]
fn a_side_is_suspected_of_what_the_main_branch_may_hide() {
    let lost = |side: &[&str], main: &[&str]| diff(side).strayed(&diff(main));
    let main = ["old", "gone", "-d/x", "+e/x"];
    assert!(lost(&["a", "d/x"], &main) && lost(&["-d/x"], &main));
    assert!(lost(&["+d/new"], &main));
    // One added in a folder this side may have renamed.
    assert!(lost(&["-g/x", "+h/x"], &["+g/new"]));
    assert!(!lost(&["old", "-gone", "d/y", "e/x", "+f/x"], &main[..3]));
    assert!(!lost(&["old", "d/y", "e/x"], &main));
    let (a, b) = (since("1", &["a"], &[1]), since("2", &["b"], &[2]));
    assert!(!a.suspects(&b) && a.apart(&b));
    assert!(a.suspects(&since("2", &["a"], &[])));
    let strayed = |base: &str| Since {
        strayed: true,
        ..since(base, &["b"], &[])
    };
    // From one commit, nothing came from the main branch.
    assert!(!a.apart(&since("1", &["b"], &[])));
    assert!(!a.suspects(&strayed("1")));
    assert!(a.suspects(&strayed("2")) && strayed("2").suspects(&a));
    let shares = since("2", &["b"], &[1]);
    assert!(a.suspects(&shares) && !a.apart(&shares) && !shares.apart(&a));
}

#[test]
fn a_side_has_a_file_unless_it_deleted_it_or_never_had_one_of_that_name() {
    let side = diff(&["a", "-gone", "+lib/new"]);
    let other = diff(&["gone", "b", "-c", "+new"]);
    let has = |file: &str| side.has(file.as_bytes(), &other);
    assert_eq!(["a", "lib/new", "b", "c"].map(has), [true; 4]);
    assert_eq!(["gone", "new", "none"].map(has), [false; 3]);
}

#[test]
fn a_merge_weighs_the_files_both_changed_and_those_that_may_be_renamed() {
    let weight = |one: &[&str], other: &[&str]| {
        let (one, other) = (diff(one), diff(other));
        assert_eq!(one.weight(&other), other.weight(&one));
        one.weight(&other)
    };
    // The common one and each side's: 1, 30 and 500.
    assert_eq!(weight(&["a=30", "b=9000"], &["a=500", "c=9000"]), 531);
    assert_eq!(weight(&["+a=30"], &["+a=20"]), 50);
    // Added files are read only to be the new name of a deleted one.
    assert_eq!(weight(&["+x=9000"], &["-y=9000"]), 0);
    assert_eq!(weight(&["+x=40", "-y=50"], &["z"]), 90);
    let whole = u64::MAX.to_string();
    let huge = ["a=9", &format!("b={whole}")];
    assert_eq!(weight(&huge, &huge), u64::MAX);
}

#[test]
fn a_file_too_large_to_merge_is_named_with_every_name_it_may_have() {
    // Whether one side added a large one, and the large ones, with files of 100 at most.
    let weighed = |one: &[&str], other: &[&str]| {
        let (one, other) = (diff(one), diff(other));
        let of = |one: &Diff, other: &Diff| {
            let weighed = one.weighed(other, 100, 9999).unwrap();
            let sure = |sure: &bool| if *sure { "!" } else { "" };
            let names = weighed.large.iter();
            let names = names.map(|(n, s)| String::from_utf8_lossy(n).into_owned() + sure(s));
            (weighed.large_added, names.collect::<Vec<String>>())
        };
        let found = of(&one, &other);
        assert_eq!(of(&other, &one), found);
        found
    };
    let names = |names: &[&str]| -> Vec<String> { names.iter().map(|n| (*n).into()).collect() };
    let none = (false, names(&[]));
    assert_eq!(weighed(&["a=100", "b=101"], &["a=100", "c=101"]), none);
    assert_eq!(weighed(&["a=100"], &["a=101"]), (false, names(&["a"])));
    assert_eq!(weighed(&["a=101>1"], &["a=101>9"]), (false, names(&["a"])));
    // Not merged when one deleted it, and in conflict all the same when both added it.
    assert_eq!(weighed(&["-a=101"], &["a=101>999"]), none);
    assert_eq!(weighed(&["+a=9"], &["+a=101"]), (true, names(&["a!"])));
    // Renamed: the new name is at least half as large, at most twice.
    let renamed = ["-a=120", "+half=60", "+less=59", "+more=242", "+twice=240"];
    let found = ["half", "twice"];
    assert_eq!(weighed(&renamed, &["a=120>9"]), (true, names(&found)));
    // Whatever the other has there, and once.
    let both = ["a=120>9", "+half=1", "+twice=1"];
    assert_eq!(weighed(&renamed, &both), (true, names(&found)));
    // The one it was renamed from is large only on the other side, or only under its new name.
    let renamed = ["-a=90", "+new=80"];
    assert_eq!(weighed(&renamed, &["a=90>101"]), (false, names(&["new"])));
    assert_eq!(weighed(&renamed, &["a=90>100"]), none);
    let larger = weighed(&["-a=90", "+new=101", "+other=100"], &["a=90>1"]);
    assert_eq!(larger, (true, names(&["new"])));
    // Not renamed: the other did not change it.
    assert_eq!(
        weighed(&["-a=90", "+new=101"], &["b=1"]),
        (true, names(&[]))
    );
    assert_eq!(weighed(&["+new=100"], &["b=1"]), none);
    // More than is read in all.
    let (one, other) = (diff(&["a=30"]), diff(&["a=500"]));
    assert!(one.weighed(&other, 999, 531).is_some());
    assert_eq!(one.weighed(&other, 999, 530), None);
}

#[test]
fn the_folders_that_may_be_renamed_are_named_but_for_the_worktrees_own() {
    let folders = |added: &[&str], other: &[&str]| {
        let mut found: Vec<String> = (diff(added).added_in(&diff(other)).iter())
            .map(|folder| String::from_utf8_lossy(folder).into())
            .collect();
        found.sort();
        found
    };
    let moved = ["-old/x", "-old/deep/y", "+new/x", "-z"];
    let found = folders(&["+old/deep/a", "+old/deep/b", "+old/c", "+d"], &moved);
    assert_eq!(found, ["old", "old/deep"]);
    assert_eq!(folders(&["old/x", "-old/y", "+older/z"], &moved), [""; 0]);
    // Only deleted.
    assert_eq!(folders(&["+old/a"], &["-old/x"]), [""; 0]);
}

#[test]
fn a_rule_names_one_file_whatever_is_in_its_name() {
    let of = |path: &str| rule(path.as_bytes()).map(|rule| String::from_utf8(rule).unwrap());
    for (path, rule) in [
        ("d/a b ", r#""/d/a b ""#),
        ("*?[x]", r#""/\\*\\?\\[x\\]""#),
        (r"a\b", r#""/a\\\\b""#),
        ("\"q\"", r#""/\042q\042""#),
        ("!#~\t\u{e9}\u{7f}", r#""/!#~\011\303\251\177""#),
    ] {
        assert_eq!(of(path), Some(format!("{rule} -merge\n")), "{path}");
    }
    assert_eq!(of("a\nb"), None);
    // Past what git reads of a line.
    let around = of("").unwrap().len();
    assert!(of(&"x".repeat(RULE - around)).is_some());
    assert_eq!(of(&"x".repeat(RULE - around + 1)), None);
}

#[test]
fn the_files_told_are_the_pairs_own_first_and_all_are_counted() {
    // `x…` is of the first one alone, `y…` of the second; `b` and `x1` are not in the second.
    let of = |names: &[&str], most| {
        let file = |name: &&str| {
            let alone = [("x", 0), ("y", 1)];
            let alone = alone.iter().find(|(start, _)| name.starts_with(start));
            let lacks = [false, *name == "b" || *name == "x1"];
            let path = name.as_bytes().to_vec();
            (Name { path, lacks }, alone.map(|(_, side)| *side))
        };
        Files::of(names.iter().map(file).collect(), most)
    };
    let names = |files: &Files| -> Vec<String> {
        let names = files.names.iter();
        let names = names.map(|name| String::from_utf8_lossy(&name.path).into());
        names.collect()
    };
    let files = of(&["x2", "b", "y", "a", "x1"], 4);
    assert_eq!(names(&files), ["a", "b", "x1", "x2"]);
    let x = sorted(vec![hashed(b"x1"), hashed(b"x2")]);
    assert_eq!((files.all, &files.alone), (5, &[x, vec![hashed(b"y")]]));
    assert_eq!(files.held(), 6 + 4 * NAME + 3 * HASH);
    let found = Merge::Found(files.clone(), of(&["abc"], 1));
    assert_eq!(found.held(), files.held() + 3 + NAME);
    let told = |hidden: &[&str], files: &Files, side| {
        let hidden = hidden.iter().map(|name| hashed(name.as_bytes())).collect();
        let told = files.told(&hidden, side);
        told.map(|told| (told.files.join(" "), told.more, told.absent.join(" ")))
    };
    let expected = |files: &str, more, absent: &str| Some((files.into(), more, absent.into()));
    assert_eq!(told(&[], &files, 1), expected("a b x1 x2", 1, "b x1"));
    assert_eq!(told(&[], &files, 0), expected("a b x1 x2", 1, ""));
    // One hidden is not counted, whether it was named or not.
    assert_eq!(told(&["x1"], &files, 1), expected("a b x2", 1, "b"));
    assert_eq!(told(&["x1", "y"], &files, 1), expected("a b x2", 0, "b"));
    let hidden = of(&["x1", "y"], 1);
    assert_eq!(told(&["y"], &hidden, 1), expected("x1", 0, "x1"));
    assert_eq!(told(&["x1", "y"], &hidden, 1), None);
    // In their order, wherever they were kept.
    let files = of(&["x", "z"], 9);
    assert_eq!(names(&files), ["z", "x"]);
    assert_eq!(told(&[], &files, 1), expected("x z", 0, ""));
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
         1 A. N... {ids} {one} {two} added\0\
         1 A. N... {ids} {one} {two} d/.hive-restore-1.tmp\0\
         1 AM N... {ids} {one} {two} .hive-restore-2.tmp\0\
         1 M. N... {ids} {one} {two} .hive-restore-3.tmp\0\
         ? .hive-restore-4.tmp\0\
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
        (b"added", Now::Staged),
        // What a restore set aside, only while it is no commit's.
        (b"d/.hive-restore-1.tmp", Now::Gone),
        (b".hive-restore-2.tmp", Now::Gone),
        (b".hive-restore-3.tmp", Now::Staged),
        (b"both ways", Now::Changed),
        (b"theirs", Now::Gone),
    ];
    assert_eq!(found, expected);
}

#[test]
fn a_merges_exit_and_output_are_read_as_git_documents_them() {
    let id = "0123456789012345678901234567890123456789";
    let of = |code, rest: &str| merged(Some(code), format!("{id}\0{rest}").as_bytes());
    assert_eq!(of(0, ""), Some(None));
    let file = |path: &str, versions: &[&str]| Conflict {
        path: path.into(),
        versions: versions.iter().map(|v| hashed(v.as_bytes())).collect(),
    };
    let files = vec![
        file("a\n", &["100755 11 2"]),
        file("b\tc", &["100644 12 1", "100644 34 3"]),
    ];
    let said = "100644 12 1\tb\tc\x00100644 34 3\tb\tc\x00100755 11 2\ta\n\0";
    assert_eq!(of(1, said), Some(Some(files)));
    assert_eq!(of(1, ""), Some(Some(Vec::new())));
    // Git printed no tree, or something else.
    for (code, out) in [(1, ""), (1, "a\0"), (0, "")] {
        assert_eq!(merged(Some(code), out.as_bytes()), None);
    }
    assert_eq!(of(1, "a\0"), None);
}

#[test]
fn gits_version_is_read_and_a_run_is_followed_by_a_rest() {
    assert_eq!(version(b"git version 2.39.5 (Apple Git-154)\n"), (2, 39));
    assert_eq!(version(b"git version 2.38"), (2, 38));
    assert_eq!(version(b"git version 2.x"), (2, 0));
    assert_eq!(version(b"nothing"), (0, 0));
    assert!((2, 37) < LIMITS.git && (2, 38) >= LIMITS.git);
    // Never more than a tenth of the time, and a little at least.
    let secs = Duration::from_secs;
    assert_eq!(rest(Duration::ZERO, 0), secs(5));
    assert_eq!(rest(Duration::MAX, 0), Duration::MAX);
    // Less and less when only pairs are left, run after run.
    let rests = [0, 1, 5, 6, 7, 8, 9, u32::MAX].map(|idle| rest(secs(1), idle).as_secs());
    assert_eq!(rests, [9, 9, 9, 18, 36, 72, 72, 72]);
    // After the run, however long it was.
    let start = Instant::now();
    assert_eq!(rested(start, secs(20), 6), start + secs(20 + 360));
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

#[test]
fn a_file_changed_as_it_was_read_has_no_marks() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a");
    std::fs::write(&path, "a").unwrap();
    let since = std::time::SystemTime::now();
    let marks = |at: std::time::SystemTime| {
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(at).unwrap();
        marks(dir.path(), &[b"a".to_vec()], Some(since)).is_some()
    };
    // A file system's clock is coarser than the service's.
    assert!(!marks(since) && !marks(since - SLACK / 2));
    assert!(marks(since - SLACK * 2));
    // A time to come says nothing of when it was written.
    assert!(marks(since + Duration::from_secs(3600)));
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

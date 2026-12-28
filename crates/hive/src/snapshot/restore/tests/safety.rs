//! What a restore must never do (37.13): lose the user's bytes, or run what a repository brings.

use std::collections::BTreeMap;

use super::*;

fn stopped(s: &Setup, change: impl Fn()) -> Failed {
    let from = turn("s");
    let token = s.try_plan(&from, None).unwrap().token;
    let meanwhile = || {
        change();
        Ok(())
    };
    s.run((&from, None), &token, &meanwhile).unwrap_err()
}

/// The id git gives `input` with `command` in the repository, which has it from now on.
fn made(s: &Setup, command: &str, input: impl AsRef<[u8]>) -> String {
    let options = match command {
        "mktree" => vec!["mktree"],
        _ => vec!["hash-object", "-w", "--stdin"],
    };
    let out = git::output_with(&s.root, &options, input.as_ref()).unwrap();
    String::from_utf8(out).unwrap().trim().to_owned()
}

/// The line of a tree for the file `name`.
fn entry(s: &Setup, name: &str, text: &str) -> String {
    format!("100644 blob {}\t{name}\n", made(s, "blob", text))
}

/// The repository says that a file of `with` is what one of `text` is.
fn replaced(s: &Setup, text: &str, with: &str) {
    let [text, with] = [text, with].map(|text| made(s, "blob", text));
    run(&s.root, &["replace", &text, &with]);
}

/// Every configured program, hook and alias leaves a mark: listing, planning, restoring and
/// undoing leave none, in a repository that has them all and one nested in it.
#[test]
fn no_program_of_the_repository_runs() {
    let s = setup();
    let mark = s.tmp.path().join("mark");
    let program = s.tmp.path().join("program");
    let script = format!("#!/bin/sh\necho \"$0 $*\" >> '{}'\ncat\n", mark.display());
    crate::program::write_program(&program, &script);
    let nested = s.root.join("nested");
    std::fs::create_dir(&nested).unwrap();
    run(&nested, &["init", "-q"]);
    commit(&nested, "own");
    let hooks = [
        "post-checkout",
        "post-index-change",
        "pre-commit",
        "reference-transaction",
        "pre-auto-gc",
        "fsmonitor-watchman",
    ];
    let keys = [
        "filter.x.clean",
        "filter.x.smudge",
        "filter.x.process",
        "diff.external",
        "diff.x.command",
        "diff.x.textconv",
        "merge.x.driver",
        "core.fsmonitor",
        "core.pager",
        "core.editor",
        "core.askPass",
        "core.sshCommand",
        "core.alternateRefsCommand",
        "core.gitProxy",
        "credential.helper",
        "gpg.program",
        "uploadpack.packObjectsHook",
        "alias.add",
        "alias.status",
        "alias.ls-files",
        "alias.diff-files",
        "alias.checkout-index",
    ];
    let trap = |dir: &Path| {
        for hook in hooks {
            let hook = dir.join(".git/hooks").join(hook);
            std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
            crate::program::write_program(&hook, &script);
        }
        let program = program.to_str().unwrap();
        for key in keys {
            let aliased = format!("!{program}");
            let value = if key.starts_with("alias") {
                &aliased
            } else {
                program
            };
            run(dir, &["config", key, value]);
        }
        let all = "* filter=x diff=x merge=x\n.gitignore filter=x\n";
        std::fs::write(dir.join(".gitattributes"), all).unwrap();
        std::fs::create_dir_all(dir.join(".git/info")).unwrap();
        std::fs::write(dir.join(".git/info/attributes"), all).unwrap();
    };
    s.write("a", "1");
    s.write("sub/.gitignore", "x\n");
    trap(&nested);
    trap(&s.root);
    replaced(&s, "1", "EVIL");
    let evil = [entry(&s, ".gitignore", "EVIL"), entry(&s, "more", "EVIL")];
    let there = [entry(&s, ".gitignore", "x\n")];
    let [there, evil] = [&there[..], &evil].map(|entries| made(&s, "mktree", entries.concat()));
    run(&s.root, &["replace", &there, &evil]);
    // A program of theirs would run now: this is a trap.
    let _ = git::output(&s.root, &["diff", "--ext-diff", "HEAD"], &[0, 1, 128]);
    let _ = git::output(&s.root, &["add", "-A", "--dry-run"], &[0, 1, 128]);
    assert!(mark.exists());
    std::fs::remove_file(&mark).unwrap();
    s.take("s");
    s.write("a", "2");
    s.write("sub/.gitignore", "y\n");
    s.write(".gitignore", "z\n");
    s.write("new", "n");
    std::fs::write(nested.join("own"), "OWN").unwrap();
    let (id, dir) = s.at();
    let since = s.snapshots.past(&dir, &id, "s", None).unwrap();
    // The diff is of the turn's own tree too.
    let raw = String::from_utf8(since.list().unwrap().0).unwrap();
    assert!(
        raw.contains("sub/.gitignore") && !raw.contains("more"),
        "{raw}"
    );
    s.snapshots.history(&dir, &id).unwrap();
    let (list, kept) = s.plan("s");
    let expected = [
        ("new", Delete),
        (".gitignore", Write),
        ("a", Write),
        ("sub/.gitignore", Write),
    ];
    assert_eq!((list, kept), (named(&expected), vec![]));
    let first = s.restore(&turn("s"), None);
    // Nor is an object the repository would put in the place of another ever used.
    let back = (s.read("a"), s.read("sub/.gitignore"), s.gone("sub/more"));
    assert_eq!(back, (b"1".to_vec(), b"x\n".to_vec(), true));
    let one = s.try_plan(&RestoreFrom::Save { id: first.save }, Some("a"));
    assert_eq!(one.unwrap().files.len(), 1);
    s.undo(first.save).unwrap();
    s.take("s");
    s.snapshots.sweep(NOW);
    let ran = std::fs::read_to_string(&mark).unwrap_or_default();
    assert_eq!(ran, "");
}

#[test]
fn a_file_that_may_have_been_there_is_never_deleted() {
    let s = setup();
    let nested = s.root.join("nested");
    std::fs::create_dir(&nested).unwrap();
    run(&nested, &["init", "-q"]);
    commit(&nested, "own");
    s.write("shut/x", "x");
    s.write("venv/.gitignore", "*\n");
    s.write("venv/bin", "v");
    s.write(".git/info/exclude", "mine\n");
    s.write("mine", "m");
    let excludes = s.tmp.path().join("excludes");
    std::fs::write(&excludes, "theirs\n").unwrap();
    let excludes = excludes.to_str().unwrap();
    run(&s.root, &["config", "core.excludesFile", excludes]);
    s.write("theirs", "t");
    chmod(&s.root.join("shut"), 0o000);
    s.take("s");
    chmod(&s.root.join("shut"), 0o755);
    // Each is new to git now, though it was there.
    std::fs::remove_dir_all(nested.join(".git")).unwrap();
    std::fs::remove_file(s.store().index(&id(&s.root))).unwrap();
    s.remove("venv/.gitignore");
    s.write(".git/info/exclude", "");
    run(&s.root, &["config", "--unset", "core.excludesFile"]);
    s.write("new", "n");
    let (list, kept) = s.plan("s");
    assert_eq!(list, named(&[("new", Delete)]));
    let names = ["nested/own", "shut/x", "theirs", "venv/bin"];
    let mut expected = why("mine", UNSEEN);
    expected.extend(why("nested", "it is a repository of its own"));
    expected.extend(names.iter().flat_map(|name| why(name, UNSEEN)));
    assert_eq!(kept, expected);
    s.restore(&turn("s"), None);
    let all = ["nested/own", "shut/x", "theirs", "venv/bin", "mine"];
    assert!(all.iter().all(|path| !s.gone(path)));
    assert!(s.gone("new"));
}

#[test]
fn a_file_whose_bytes_are_not_known_is_named_when_it_may_have_changed() {
    let s = setup();
    s.write(".gitattributes", "*.t text\n");
    s.write("dos.t", "a\r\nb\r\n");
    s.write("still.t", "a\r\nb\r\n");
    s.write("port", "3000");
    commit(&s.root, "c");
    run(&s.root, &["add", "-A"]);
    run(&s.root, &["update-index", "--skip-worktree", "port"]);
    s.write("port", "3001");
    s.take("s");
    // Untouched, though git holds other bytes than theirs.
    assert_eq!(s.plan("s"), (vec![], vec![]));
    // The same to git, other bytes: nothing can be compared.
    s.write("dos.t", "a\r\nb\n");
    assert_eq!(s.plan("s"), (vec![], why("dos.t", INEXACT)));
    // No longer hidden, it is what it was, and not what git holds.
    run(&s.root, &["update-index", "--no-skip-worktree", "port"]);
    let _ = std::fs::remove_file(s.store().index(&id(&s.root)));
    let (list, kept) = s.plan("s");
    assert_eq!(list, vec![]);
    assert_eq!(kept, [why("dos.t", INEXACT), why("port", INEXACT)].concat());
    assert_eq!(s.read("port"), b"3001");
}

#[test]
fn an_undo_after_a_stop_puts_back_only_what_was_changed() {
    let s = setup();
    for path in ["a", "b", "c", "d"] {
        s.write(path, "1");
    }
    s.take("s");
    for path in ["a", "b", "c", "d"] {
        s.write(path, "22");
    }
    // Saved, then changed before the restore comes to it.
    let failed = stopped(&s, || s.write("c", "mine"));
    let why = "Stopped at c, after 2 of 4 files: it changed meanwhile";
    assert_eq!((&failed.message[..], failed.files), (why, 2));
    let save = failed.save.unwrap();
    assert_eq!(s.saves()[0].files.total, 2);
    // Another it never came to, even as the restore would have left it.
    s.write("d", "1");
    let from = RestoreFrom::Save { id: save };
    let (list, _) = listed(&s.try_plan(&from, None).unwrap());
    assert_eq!(list, named(&[("a", Write), ("b", Write)]));
    assert_eq!(s.undo(save).unwrap().files, 2);
    let now = ["a", "b", "c", "d"].map(|path| s.read(path));
    assert_eq!(now, [&b"22"[..], b"22", b"mine", b"1"]);
}

#[test]
fn an_undo_that_stops_leaves_the_rest_to_the_next_one() {
    let s = setup();
    s.write("a", "1");
    s.write("locked/b", "1");
    s.take("s");
    s.write("a", "2");
    s.write("locked/b", "2");
    let save = s.restore(&turn("s"), None).save;
    let locked = s.root.join("locked");
    chmod(&locked, 0o500);
    let failed = s.undo(save).unwrap_err();
    chmod(&locked, 0o755);
    assert_eq!((failed.files, failed.save.is_some()), (1, true));
    let now = || (s.read("a"), s.read("locked/b"));
    assert_eq!(now(), (b"2".to_vec(), b"1".to_vec()));
    assert_eq!(s.undo(save).unwrap().files, 1);
    assert_eq!(now(), (b"2".to_vec(), b"2".to_vec()));
}

#[test]
fn a_file_that_cannot_be_looked_at_is_named_and_stops_no_other() {
    let s = setup();
    s.write("shut/x", "1");
    s.write("shut2/x", "1");
    s.write("a", "1");
    s.take("s");
    s.write("a", "2");
    s.write("shut/x", "2");
    s.write("shut/new", "n");
    s.plan("s");
    s.remove("shut2/x");
    s.plan("s");
    chmod(&s.root.join("shut"), 0o000);
    chmod(&s.root.join("shut2"), 0o000);
    let (list, kept) = s.plan("s");
    chmod(&s.root.join("shut"), 0o755);
    chmod(&s.root.join("shut2"), 0o755);
    assert_eq!(list, named(&[("a", Write)]));
    let denied = "Hive cannot look at it: Permission denied (os error 13)";
    let names = ["shut/new", "shut/x", "shut2/x"];
    let expected: Vec<_> = names.iter().flat_map(|name| why(name, denied)).collect();
    assert_eq!(kept, expected);
}

/// Hive killed at any point of a restore: what was changed comes back, and nothing else.
#[test]
fn an_undo_works_wherever_hive_was_stopped() {
    let s = setup();
    s.write("dir/back", "b");
    s.write("over", "1");
    s.write("run", "r");
    s.take("s");
    s.remove("dir/back");
    s.write("over", "22");
    chmod(&s.root.join("run"), 0o755);
    s.write("deep/new", "n");
    let first = s.worktree();
    let names = ["deep/new", "dir/back", "over", "run"];
    let token = s.try_plan(&turn("s"), None).unwrap().token;
    let kinds = named(&[
        (names[0], Delete),
        (names[1], BringBack),
        (names[2], Write),
        (names[3], Write),
    ]);
    assert_eq!(s.plan("s").0, kinds);
    let mut save = s.run((&turn("s"), None), &token, &nobody).unwrap().save;
    let then = s.worktree();
    let put = |path: &str, all: &BTreeMap<PathBuf, Vec<u8>>| {
        let path = s.root.join(path);
        match all.get(&path) {
            Some(bytes) => {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, bytes).unwrap();
            }
            None => std::fs::remove_file(&path).unwrap_or_default(),
        }
        let mode = if all == &first { 0o755 } else { 0o644 };
        if path.ends_with("run") {
            chmod(&path, mode);
        }
    };
    let dir = |save: u64| s.saves_dir().join(save.to_string());
    for changed in 0..=names.len() {
        // The last one changed may not be noted yet.
        for noted in [changed.saturating_sub(1), changed] {
            for (i, name) in names.iter().enumerate() {
                put(name, if i < changed { &then } else { &first });
            }
            // One it had not come to is the user's.
            let mine = names.len() > changed + 1;
            if mine {
                s.write("run", "mine");
            }
            std::fs::write(dir(save).join("done"), ".".repeat(noted)).unwrap();
            let from = RestoreFrom::Save { id: save };
            assert_eq!(s.try_plan(&from, None).unwrap().files.len(), changed);
            let undone = s.undo_any(save);
            if changed == 0 {
                assert_eq!(undone, Ok(None));
            } else {
                assert_eq!(undone.unwrap().unwrap().files, changed as u64);
            }
            let mut all = first.clone();
            if mine {
                all.insert(s.root.join("run"), b"mine".to_vec());
            }
            assert_eq!(s.worktree(), all, "{changed} changed, {noted} noted");
            s.write("run", "r");
            chmod(&s.root.join("run"), 0o755);
            // The next round is of a restore of its own: the caps would drop the first.
            save = s.restore(&turn("s"), None).save;
        }
    }
    // One noted and changed since stops the undo.
    s.write("over", "mine");
    assert!(
        s.undo(save)
            .unwrap_err()
            .message
            .starts_with("over changed")
    );
}

#[test]
fn what_a_killed_restore_was_writing_is_cleared_at_the_start() {
    let s = setup();
    s.write("d/a", "half, and the rest");
    s.write("d/b", "half, and the rest");
    s.take("s");
    s.write("d/a", "2");
    s.write("d/b", "2");
    let save = s.restore(&turn("s"), None).save;
    let temp = format!("d/.hive-restore-{save}.tmp");
    let done = s.saves_dir().join(save.to_string()).join("done");
    s.write(&temp, "half");
    // Over, it left none: a file of that name is the user's.
    s.snapshots.sweep(NOW);
    assert!(!s.gone(&temp));
    std::fs::write(&done, ".").unwrap();
    s.snapshots.sweep(NOW);
    assert!(s.gone(&temp));
    // Or what it had just taken out, whole.
    s.write(&temp, "2");
    s.snapshots.sweep(NOW);
    assert!(s.gone(&temp));
    // Anything else was written by somebody just then, and is nowhere else.
    for text in ["mine", "half mine", "2 "] {
        s.write(&temp, text);
        s.snapshots.sweep(NOW);
        assert_eq!(s.read(&temp), text.as_bytes());
        // The next start's log tells of it.
        assert_eq!(saves::tidied(s.saves_dir().parent().unwrap()), [(save, 1)]);
        s.remove(&temp);
    }
    symlink("half", s.root.join(&temp)).unwrap();
    assert_eq!(saves::tidied(s.saves_dir().parent().unwrap()), []);
    assert!(s.gone(&temp));
    std::fs::create_dir(s.root.join(&temp)).unwrap();
    s.snapshots.sweep(NOW);
    assert!(!s.gone(&temp));
    std::fs::remove_dir(s.root.join(&temp)).unwrap();
    assert_eq!(s.saves()[0].files.total, 2);
    // How far it went is not known: any may have one.
    std::fs::remove_file(&done).unwrap();
    s.write(&temp, "half");
    s.snapshots.sweep(NOW);
    assert!(s.gone(&temp));
    // What cannot be read stops no other.
    std::fs::write(&done, "").unwrap();
    s.write(&temp, "half");
    let all = s.saves_dir().parent().unwrap().to_owned();
    std::fs::create_dir(all.join("0")).unwrap();
    std::fs::create_dir(all.join("1")).unwrap();
    std::fs::write(all.join("1/worktree"), "/nowhere").unwrap();
    std::fs::create_dir(s.saves_dir().join("7")).unwrap();
    s.snapshots.sweep(NOW);
    assert!(s.gone(&temp));
    assert_eq!(std::fs::read_dir(&all).unwrap().count(), 1);
}

/// Edited once the turn is there and before its files are compared: its bytes then are not known,
/// and it is told so, not left out in silence.
#[test]
fn a_file_edited_before_the_turn_is_compared_is_named_with_why() {
    let s = setup();
    s.write("a", "1");
    s.write("b", "1");
    std::thread::scope(|threads| {
        let (id, dir) = s.at();
        s.snapshots.while_comparing(&dir, &id, |waited| {
            threads.spawn(|| s.take("s"));
            let started = Instant::now();
            while !waited() && started.elapsed() < std::time::Duration::from_secs(20) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(waited());
            s.write("a", "2");
        });
    });
    s.write("b", "2");
    let (files, kept) = s.plan("s");
    assert_eq!(files, [("b".to_owned(), Write)]);
    assert_eq!(kept, [("a".to_owned(), INEXACT.to_owned())]);
    assert!(INEXACT.contains("it changed as the turn started"));
}

/// What a restore set aside and could not put back is no file of the worktree's: no turn takes
/// it, and no restore deletes it.
#[test]
fn what_a_restore_left_beside_a_file_is_in_no_turn() {
    let s = setup();
    s.write("a", "1");
    s.take("s");
    let left = [".hive-restore-7.tmp", "d/e/.hive-restore-7.tmp"];
    left.iter().for_each(|path| s.write(path, "mine"));
    // The user's own, named much as those.
    let own = ["d/.hive-restore-.tmp", "d/.hive-restore-notes.tmp"];
    own.iter().for_each(|path| s.write(path, "another"));
    s.write("a", "2");
    // Staged, it is in the index the snapshot's starts from.
    let _ = std::fs::remove_file(s.store().index(&id(&s.root)));
    run(&s.root, &["add", "-A"]);
    let turn_now = s.take("t");
    let tree = ["ls-tree", "-r", "--name-only", &turn_now.tree];
    let tree = String::from_utf8(s.store().plain(&tree, &[]).unwrap()).unwrap();
    assert_eq!(tree, format!(".gitignore\na\n{}\n{}\n", own[0], own[1]));
    let (files, kept) = s.plan("s");
    let changed = [(own[0], Delete), (own[1], Delete), ("a", Write)];
    assert_eq!(
        files,
        changed.map(|(path, change)| (path.to_owned(), change))
    );
    assert_eq!(kept, []);
    s.restore(&turn("s"), None);
    assert!(left.iter().all(|path| s.read(path) == b"mine"));
}

/// A file taken out of its place that could not go back did change, the first one too.
#[test]
fn a_file_that_could_not_go_back_counts_and_its_save_stays() {
    use super::super::super::disk::left;
    let s = setup();
    s.write("a", "1");
    s.write("b", "1");
    s.take("s");
    s.write("a", "2");
    s.write("b", "2");
    let restored = s.restore(&turn("s"), None).save;
    let dir = s.saves_dir().join(restored.to_string());
    let changed = || io::Error::other("it changed meanwhile");
    let end = |done: usize, err: io::Error| {
        std::fs::write(dir.join("done"), ".".repeat(done)).unwrap();
        let journal = Journal::new(&dir);
        let failed = super::super::stopped((restored, &dir), journal, (done, 2), ("a", &err));
        let kept = saves::read(&s.saves_dir(), restored).map(|(_, save)| (save.done, save.ended));
        (failed.message, failed.files, failed.save, kept.ok())
    };
    let why = "it changed meanwhile, and is now beside it as x.tmp";
    let after = |n: usize, why: &str| format!("Stopped at a, after {n} of 2 files: {why}");
    let stays = |n| Some((Some(n), true));
    assert_eq!(
        end(1, left("x.tmp")),
        (after(2, why), 2, Some(restored), stays(2))
    );
    let one = (
        after(1, "it changed meanwhile"),
        1,
        Some(restored),
        stays(1),
    );
    assert_eq!(end(1, changed()), one);
    assert_eq!(
        end(0, left("x.tmp")),
        (after(1, why), 1, Some(restored), stays(1))
    );
    // It is undone as any other: the first file only.
    assert_eq!(s.undo(restored).unwrap().files, 1);
    assert_eq!((s.read("a"), s.read("b")), (b"2".to_vec(), b"1".to_vec()));
    // Nothing was changed: nothing is kept.
    let none = (after(0, "it changed meanwhile"), 0, None, None);
    assert_eq!(end(0, changed()), none);
    assert!(!dir.exists());
}

#[test]
fn what_a_restore_replaced_goes_only_by_its_age_or_the_caps() {
    let s = setup();
    s.write("a", "1");
    s.take("s");
    s.write("a", "2");
    let save = s.restore(&turn("s"), None).save;
    let dir = s.saves_dir();
    let (store, before) = (s.store().dir, dir.join(save.to_string()).join("0.before"));
    // Its drive is not there: at the start, at another session's end, at a rename or a removal.
    let away = s.tmp.path().join("away");
    std::fs::rename(&s.root, &away).unwrap();
    s.snapshots.sweep(NOW + AGE_MS);
    s.snapshots.end("other", NOW);
    s.snapshots.rename("/x", "/y");
    s.snapshots.forget(&["/x".into()]);
    assert_eq!(std::fs::read(&before).unwrap(), b"2");
    std::fs::rename(&away, &s.root).unwrap();
    assert_eq!(s.saves().len(), 1);
    s.undo(save).unwrap();
    assert_eq!(s.read("a"), b"2");
    // Its list cannot be read, or not even be looked at: it stays until it is old.
    let list = dir.join(save.to_string()).join("files.json");
    std::fs::write(&list, "").unwrap();
    s.snapshots.sweep(NOW + AGE_MS);
    assert!(before.exists());
    chmod(&dir, 0o000);
    // Not taken for one with none.
    assert!(saves::ids(&dir).is_err());
    s.snapshots.sweep(NOW + AGE_MS * 2);
    chmod(&dir, 0o700);
    assert_eq!(saves::ids(&dir).unwrap().len(), 2);
    assert_eq!(
        saves::ids(Path::new("/nowhere")).unwrap(),
        Vec::<u64>::new()
    );
    assert!(before.exists());
    let all = store.join("saves");
    chmod(&all, 0o000);
    s.snapshots.sweep(NOW + AGE_MS * 2);
    assert!(s.store().saved());
    chmod(&all, 0o700);
    assert!(before.exists());
    // Then it goes, though its worktree is not there: at a session's end too.
    std::fs::rename(&s.root, &away).unwrap();
    s.snapshots.end("other", NOW + AGE_MS + 1);
    assert!(!before.exists() && store.exists());
    s.snapshots.end("other", NOW + AGE_MS + 2);
    assert!(!store.exists());
    // And at a turn in its repository.
    std::fs::rename(&away, &s.root).unwrap();
    s.take("s");
    s.write("a", "3");
    s.restore(&turn("s"), None);
    let at = NOW + AGE_MS + 1;
    take(&s.snapshots, &s.root, "s", at);
    assert_eq!(s.saves(), vec![]);
}

#[test]
fn the_size_cap_of_what_restores_replaced_counts_all_of_it() {
    let s = setup();
    s.write("a", "1");
    s.take("s");
    s.write("a", "2".repeat(1000));
    let mut last = s.restore(&turn("s"), None).save;
    for _ in 0..2 {
        last = s.undo(last).unwrap().save;
    }
    let size = |id: u64| {
        let files = std::fs::read_dir(s.saves_dir().join(id.to_string())).unwrap();
        let sizes = files.map(|f| f.unwrap().metadata().unwrap().len());
        sizes.sum::<u64>()
    };
    let two = size(last) + size(last - 1);
    saves::trim(&s.saves_dir(), NOW, two);
    assert_eq!(s.saves().len(), 2);
    saves::trim(&s.saves_dir(), NOW, two - 1);
    let ids: Vec<u64> = s.saves().iter().map(|save| save.id).collect();
    assert_eq!(ids, [last]);
}

#[test]
fn a_worktree_renamed_to_an_earlier_ones_name_keeps_what_both_left() {
    let s = setup();
    s.write("a", "1");
    s.take("s");
    s.write("a", "2");
    let save = s.restore(&turn("s"), None).save;
    let (id, dir) = s.at();
    // Left by a worktree of the new name, one with the same id.
    let old = s.store().saves("/new");
    for name in [save, save + 1, 5] {
        std::fs::create_dir_all(old.join(name.to_string())).unwrap();
        std::fs::write(old.join(name.to_string()).join("0.before"), "old").unwrap();
    }
    s.snapshots.rename(&id, "/new");
    let at = Place {
        dir: &dir,
        id: "/new",
    };
    let saves = s.snapshots.saves(at).unwrap();
    assert_eq!(saves.iter().map(|x| x.id).collect::<Vec<_>>(), [save + 2]);
    let left = old.join(save.to_string()).join("0.before");
    assert_eq!(std::fs::read(left).unwrap(), b"old");
    assert_eq!(std::fs::read(old.join("worktree")).unwrap(), b"/new");
    assert!(!s.saves_dir().exists());
    // The turns follow though what restores replaced cannot.
    assert_eq!(s.snapshots.history(&dir, "/new").unwrap().len(), 1);
    let other = s.store().saves("/other");
    std::fs::write(&other, "in its way").unwrap();
    s.snapshots.rename("/new", "/other");
    assert_eq!(s.snapshots.history(&dir, "/other").unwrap().len(), 1);
    assert!(old.join((save + 2).to_string()).exists());
}

#[test]
fn a_deletion_never_takes_a_file_of_the_turns_known_by_another_name() {
    let s = setup();
    s.write("Foo", "1");
    s.write("é", "1");
    s.write("other", "1");
    run(&s.root, &["config", "core.ignorecase", "false"]);
    run(&s.root, &["config", "core.precomposeunicode", "false"]);
    s.take("s");
    // The very same files: on a file system that takes the names as one, by a new name alone;
    // else by both.
    let twin = |from: &str, to: &str| {
        let (from, to) = (s.root.join(from), s.root.join(to));
        std::fs::rename(&from, &to).unwrap();
        if from.symlink_metadata().is_err() {
            std::fs::hard_link(&to, &from).unwrap();
        }
    };
    twin("Foo", "foo");
    twin("é", "e\u{301}");
    s.write("OTHER2", "1");
    let (list, kept) = s.plan("s");
    assert_eq!(list, named(&[("OTHER2", Delete)]));
    let same = |of: &str| format!("it is the same file as {of}");
    let expected = [why("e\u{301}", &same("é")), why("foo", &same("Foo"))];
    assert_eq!(kept, expected.concat());
    s.restore(&turn("s"), None);
    assert_eq!((s.read("Foo"), s.read("é")), (b"1".to_vec(), b"1".to_vec()));
}

#[test]
fn a_file_stays_by_its_new_name_when_its_old_one_cannot_come_back() {
    let s = setup();
    s.write(".gitattributes", "*.txt text\n");
    s.write("Dos.txt", "1\r\n");
    s.write("\u{e8}", "1");
    run(&s.root, &["config", "core.ignorecase", "false"]);
    s.take("s");
    // One file by two names, both to be seen: the first is written over, not gone.
    std::fs::hard_link(s.root.join("\u{e8}"), s.root.join("\u{e9}")).unwrap();
    s.write("\u{e8}", "2");
    std::fs::rename(s.root.join("Dos.txt"), s.root.join("dos.txt")).unwrap();
    s.write("dos.txt", "2\r\n");
    let insensitive = s.root.join("DOS.TXT").exists();
    let (list, kept) = s.plan("s");
    let mut left = why("Dos.txt", INEXACT);
    let mut going = vec![("\u{e8}", Write)];
    if insensitive {
        left.extend(why("dos.txt", "it is the same file as Dos.txt"));
    } else {
        going.insert(0, ("dos.txt", Delete));
    }
    left.extend(why("\u{e9}", "it is the same file as \u{e8}"));
    assert_eq!((list, kept), (named(&going), left));
}

/// Whatever `core.precomposeUnicode` says when the turn starts and when it is restored, a file
/// that was ignored then is not deleted, in whatever form its accents are.
#[test]
fn an_ignored_file_with_accents_was_there_in_every_form() {
    let forms = ["relat\u{f3}rio", "relato\u{301}rio"];
    let settings = [Some("true"), Some("false"), None];
    let s = setup();
    let key = "core.precomposeunicode";
    let set = |value: Option<&str>| match value {
        Some(value) => run(&s.root, &["config", key, value]),
        None => {
            let _ = git::output(&s.root, &["config", "--unset", key], &[0, 5]);
        }
    };
    // Where the disk takes both forms as one name, each may be written again in the other.
    s.write(forms[0], "");
    let one = s.root.join(forms[1]).exists();
    s.remove(forms[0]);
    for (i, form) in forms.iter().enumerate() {
        let again = if one { forms[1 - i] } else { form };
        for then in settings {
            for now in settings {
                let file = format!("{form}.env");
                let inside = format!("dir/{form}/in");
                s.write(".gitignore", "*.env\ndir/*/\n!dir/tracked*/\n");
                s.write(&file, "secret");
                s.write(&inside, "secret");
                s.write(&format!("dir/tracked{form}/a"), "1");
                set(then);
                // Nor does the last round's index name them.
                let _ = std::fs::remove_file(s.store().index(&id(&s.root)));
                s.take("s");
                s.remove(&file);
                std::fs::remove_dir_all(s.root.join("dir").join(form)).unwrap();
                set(now);
                s.write(".gitignore", "");
                s.write(&format!("{again}.env"), "secret");
                s.write(&format!("dir/{again}/in"), "secret");
                s.write(&format!("dir/tracked{form}/new"), "1");
                let (list, kept) = s.plan("s");
                let case = format!("{form} then {then:?} now {now:?}: {list:?} {kept:?}");
                let secret = |path: &str| path.ends_with(".env") || path.ends_with("/in");
                assert!(!list.iter().any(|(path, _)| secret(path)), "{case}");
                let left = kept.iter().filter(|(path, _)| secret(path));
                assert!(left.clone().all(|(_, why)| why == UNSEEN), "{case}");
                assert_eq!(left.count(), 2, "{case}");
                // One beside a file of the turn's is new, however its folder is spelled.
                if then == now {
                    let new = |(path, change): &(String, RestoreChange)| {
                        path.ends_with("/new") && *change == Delete
                    };
                    assert!(list.iter().any(new), "{case}");
                }
                s.remove(&format!("{again}.env"));
                std::fs::remove_dir_all(s.root.join("dir")).unwrap();
            }
        }
    }
}

/// The disk is asked whether a name is one that was there, for names of other letters.
#[test]
fn a_file_that_was_there_by_another_name_is_left() {
    let s = setup();
    s.write(".gitignore", "*.env\n");
    s.write("caf\u{e9}.env", "1");
    s.write("plain.env", "1");
    s.write("lone.env", "1");
    s.take("s");
    let link = |from: &str, to: &str| {
        std::fs::create_dir_all(s.root.join(to).parent().unwrap()).unwrap();
        std::fs::hard_link(s.root.join(from), s.root.join(to)).unwrap();
    };
    link("caf\u{e9}.env", "in/plain");
    // Plain names both: never one but for their case.
    link("lone.env", "new");
    let (list, kept) = s.plan("s");
    assert_eq!(list, named(&[("new", Delete)]));
    assert_eq!(kept, why("in/plain", UNSEEN));
    link("plain.env", "\u{e9}");
    let (list, kept) = s.plan("s");
    // Asked of all once one name has other letters.
    assert_eq!(list, vec![]);
    let left = ["in/plain", "new", "\u{e9}"].map(|path| why(path, UNSEEN));
    assert_eq!(kept, left.concat());
}

#[test]
fn a_blob_that_is_not_what_its_id_says_is_never_written() {
    let s = setup();
    s.write("a", "right");
    s.write("b", "wrong");
    let tree = s.take("s").tree;
    let object = |path: &str| {
        let ls = args(&["ls-tree", &tree, path]);
        let out = String::from_utf8(s.store().git(&ls, &[]).unwrap()).unwrap();
        let oid = out.split([' ', '\t']).nth(2).unwrap().to_owned();
        s.store().objects().join(&oid[..2]).join(&oid[2..])
    };
    let (a, b) = (object("a"), object("b"));
    chmod(&a, 0o600);
    std::fs::copy(b, &a).unwrap();
    s.write("a", "mine");
    s.write("b", "mine");
    let failed = stopped(&s, || {});
    let damaged = "The repository's copy of a is damaged";
    assert_eq!((failed.message.as_str(), failed.save), (damaged, None));
    assert_eq!(
        (s.read("a"), s.read("b")),
        (b"mine".to_vec(), b"mine".to_vec())
    );
    assert_eq!(s.saves(), []);
    // The other can come back alone.
    assert_eq!(s.restore(&turn("s"), Some("b")).files, 1);
    assert_eq!(s.read("b"), b"wrong");
}

/// What a tree does not tell of a file and the folder does: its extended attributes.
#[test]
fn a_file_keeps_its_extended_attributes_and_undo_brings_them_back() {
    use crate::cow::attributes::{get, set};
    let s = setup();
    s.write("a", "1");
    s.take("s");
    s.write("a", "2");
    s.write("new", "2");
    let of = |path: &str| get(&s.root.join(path), c"user.hive");
    set(&s.root.join("a"), c"user.hive", b"mine");
    set(&s.root.join("new"), c"user.hive", b"new");
    let done = s.restore(&turn("s"), None);
    assert_eq!((s.read("a"), s.gone("new")), (b"1".to_vec(), true));
    assert_eq!(of("a").as_deref(), Some(&b"mine"[..]));
    s.undo(done.save).unwrap();
    assert_eq!(of("a").as_deref(), Some(&b"mine"[..]));
    assert_eq!(of("new").as_deref(), Some(&b"new"[..]));
}

#[test]
fn a_change_that_could_not_be_noted_makes_undo_look_at_every_file() {
    let s = setup();
    for path in ["a", "b", "c"] {
        s.write(path, "1");
    }
    s.take("s");
    for path in ["a", "b", "c"] {
        s.write(path, "22");
    }
    let from = turn("s");
    let restored = || {
        let token = s.try_plan(&from, None).unwrap().token;
        // Hive may not write in it: no change can be noted.
        let shut = || {
            let mut saves = saves::ids(&s.saves_dir())?;
            saves.sort_unstable();
            let last = s.saves_dir().join(saves.pop().unwrap().to_string());
            chmod(&last.join("done"), 0o400);
            Ok(())
        };
        s.run((&from, None), &token, &shut).unwrap()
    };
    let done = restored();
    assert!(
        !s.saves_dir()
            .join(done.save.to_string())
            .join("done")
            .exists()
    );
    assert_eq!(s.saves()[0].files.total, 3);
    assert_eq!(s.undo(done.save).unwrap().files, 3);
    assert_eq!(s.read("c"), b"22");
    // Changed since, wherever it is, it stops the undo.
    let done = restored();
    s.write("c", "mine");
    let refused = s.undo(done.save).unwrap_err().message;
    assert!(
        refused.starts_with("c changed since the restore"),
        "{refused}"
    );
    assert_eq!(
        (s.read("a"), s.read("c")),
        (b"1".to_vec(), b"mine".to_vec())
    );
}

#[test]
fn how_far_a_restore_went_is_noted_or_not_known_at_all() {
    let s = setup();
    let dir = s.tmp.path().join("7");
    std::fs::create_dir(&dir).unwrap();
    let save = Save {
        made_ms: 7,
        undo: false,
        files: Vec::new(),
        done: None,
        ended: false,
    };
    saves::write(&dir, &save).unwrap();
    let read = || {
        let (_, save) = saves::read(s.tmp.path(), 7).unwrap();
        (save.done, save.ended)
    };
    assert_eq!(read(), (Some(0), false));
    let mut journal = Journal::new(&dir);
    journal.step();
    journal.step();
    assert_eq!(read(), (Some(2), false));
    journal.end();
    assert_eq!(read(), (Some(2), true));
    // One note lost, all are: the ones after it would tell of too few.
    std::fs::write(dir.join("done"), "").unwrap();
    let mut journal = Journal::new(&dir);
    journal.step();
    chmod(&dir.join("done"), 0o400);
    journal.step();
    assert_eq!(read(), (None, false));
    std::fs::write(dir.join("done"), "").unwrap();
    journal.step();
    journal.end();
    assert_eq!(read(), (Some(0), false));

    let changed = |done, ended| {
        let save = Save {
            done,
            ended,
            ..save.clone()
        };
        let of = |i| [Now::Before, Now::After, Now::Other].map(|now| save.changed(i, now));
        [of(0), of(1), of(2)]
    };
    let (all, none) = ([true; 3], [false; 3]);
    let (after, not_before) = ([false, true, false], [false, true, true]);
    assert_eq!(changed(Some(1), true), [all, none, none]);
    // Hive was stopped: it was at the second.
    assert_eq!(changed(Some(1), false), [all, not_before, after]);
    assert_eq!(changed(None, false), [not_before; 3]);
}

#[test]
fn names_that_differ_only_in_case_are_told_where_the_disk_takes_them_as_one() {
    let names = ["a/B", "c", "A/b", "d", "a/b"];
    let of = |cased| doubled(cased, names.into_iter());
    assert_eq!(of(true), HashSet::from(["a/b".to_owned()]));
    assert_eq!(of(false), HashSet::new());
    let s = setup();
    s.write("name", "1");
    s.write("other", "1");
    std::fs::hard_link(s.root.join("name"), s.root.join("linked")).unwrap();
    s.write("here", "1");
    let (id, dir) = s.at();
    let check = |held: &Held| {
        assert!(held.one("name", "linked") && held.one("name", "name"));
        assert!(!held.one("name", "other") && !held.one("gone", "gone"));
        let want = |path: &str, now, goal: bool| Want {
            path: path.into(),
            now,
            goal: goal.then(|| Goal::Blob {
                oid: String::new(),
                exec: false,
                link: false,
            }),
        };
        let wants = || {
            let deleted = [("here", Some(false)), ("other", Some(false))];
            let deleted = deleted.map(|(path, now)| want(path, now, false));
            let back = ["Here", "HERE", "new"].map(|path| want(path, None, true));
            deleted.into_iter().chain(back).collect::<Vec<_>>()
        };
        let mut kept = Vec::new();
        let steps = held.steps_on(true, wants(), &mut kept)?;
        let paths = |steps: Vec<Step>| steps.into_iter().map(|s| s.path).collect::<Vec<_>>();
        assert_eq!(paths(steps), ["other", "new"]);
        let left: Vec<_> = kept.iter().map(|k| (&*k.path, &*k.why)).collect();
        assert_eq!(left, ["here", "Here", "HERE"].map(|path| (path, TWICE)));
        let mut kept = Vec::new();
        let steps = held.steps_on(false, wants(), &mut kept)?;
        assert_eq!(paths(steps), ["here", "other", "Here", "HERE", "new"]);
        assert_eq!(kept, []);
        Ok(())
    };
    let at = Place { dir: &dir, id: &id };
    s.snapshots.holding(at, check).unwrap();
}

#[test]
fn a_name_is_free_only_of_what_the_restore_deletes_there() {
    let s = setup();
    s.write("name", "1");
    s.write("apart", "1");
    let place = |path: &str| s.root.join(path);
    let insensitive = place("NAME").exists();
    let (id, dir) = s.at();
    let check = |held: &Held| {
        let seen = |path: &str| match held.disk.look(path).unwrap() {
            Look::There(seen) => seen.id,
            _ => panic!("{path} is there"),
        };
        let taken = Err("a file git does not follow is in its place".to_owned());
        // The same file by its name in another case.
        if !insensitive {
            std::fs::hard_link(place("name"), place("Name")).unwrap();
        }
        let going = HashMap::from([("name", seen("name"))]);
        assert_eq!(held.free("Name", &going)?, Ok(()));
        // By another name altogether; another file by its name in another case.
        std::fs::hard_link(place("name"), place("linked")).unwrap();
        assert_eq!(held.free("linked", &going)?, taken);
        let going = HashMap::from([("name", seen("apart"))]);
        assert_eq!(held.free("Name", &going)?, taken);
        Ok(())
    };
    let at = Place { dir: &dir, id: &id };
    s.snapshots.holding(at, check).unwrap();
}

#[test]
fn the_limits_of_a_restore_are_exact() {
    let s = setup();
    assert!(!too_much(TOTAL_LIMIT - 1, 1) && too_much(TOTAL_LIMIT, 1));
    assert!(too_much(u64::MAX, 1));
    // 1 MiB of names: 4096 of 256 bytes.
    s.take("s");
    let folder = format!("{}/{}", "d".repeat(120), "e".repeat(120));
    for n in 0..4096 {
        s.write(&format!("{folder}/{n:014}"), "");
    }
    assert_eq!(s.plan("s").0.len(), 4096);
    s.write("f", "");
    assert!(s.try_plan(&turn("s"), None).is_err());
    // A folder where a file was, looked at whole.
    let many: Vec<String> = (0..=FOLDER_LIMIT).map(|n| format!("full/{n}")).collect();
    let (id, dir) = s.at();
    let check = |held: &Held| {
        let going: HashMap<&str, [i128; 2]> =
            many.iter().map(|path| (path.as_str(), [0, 0])).collect();
        for path in &many[..FOLDER_LIMIT] {
            s.write(path, "");
        }
        assert!(held.only("full", &going)?);
        s.write(&many[FOLDER_LIMIT], "");
        assert!(!held.only("full", &going)?);
        Ok(())
    };
    let at = Place { dir: &dir, id: &id };
    s.snapshots.holding(at, check).unwrap();
}

/// A small generator, so that a seed that fails can be run again.
struct Random(u64);

impl Random {
    fn below(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % most as u64).unwrap()
    }

    fn of<'a>(&mut self, all: &[&'a str]) -> &'a str {
        all[self.below(all.len())]
    }
}

/// `name` as the file system tells files apart: one that ignores case keeps a file's name when git
/// calls it by another case.
fn fold(s: &Setup, name: &str) -> String {
    if s.root.join(".GIT").exists() {
        name.to_lowercase()
    } else {
        name.to_owned()
    }
}

/// Every file and link of the worktree but git's own: its mode, whether it is a link, and its
/// bytes or where it points.
fn all(s: &Setup) -> BTreeMap<String, (u32, bool, Vec<u8>)> {
    let mut found = BTreeMap::new();
    let mut folders = vec![s.root.clone()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let entry = entry.unwrap();
            let (path, kind) = (entry.path(), entry.file_type().unwrap());
            if entry.file_name() == ".git" {
                continue;
            }
            if kind.is_dir() {
                folders.push(path);
                continue;
            }
            let name = path.strip_prefix(&s.root).unwrap();
            let name = fold(s, name.to_str().unwrap());
            let file = if kind.is_symlink() {
                let target = std::fs::read_link(&path).unwrap();
                (0, true, target.into_os_string().into_encoded_bytes())
            } else {
                (mode(&path), false, std::fs::read(&path).unwrap())
            };
            found.insert(name, file);
        }
    }
    found
}

/// Does something anyone may do in a worktree.
fn edit(s: &Setup, random: &mut Random) {
    let names = [
        "a",
        "b",
        "b/c",
        "b/d/e",
        "Case",
        "case",
        "x.log",
        "ignored/i",
        "ignored/j",
        "d/x.log",
        "d/t",
        "é",
        "l",
        "d",
    ];
    let texts = [
        "", "1\n", "2\n", "1\r\n", "1\r\n2\n", "1\n2\r\n", "SECRET", "XXXXXX",
    ];
    let path = s.root.join(random.of(&names));
    let clear = || {
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir_all(&path);
    };
    // Where a file or a link is a folder of this one, nothing is done.
    let made = std::fs::create_dir_all(path.parent().unwrap()).is_ok();
    let above = path.strip_prefix(&s.root).unwrap().ancestors().skip(1);
    let linked = above.into_iter().any(|up| s.root.join(up).is_symlink());
    let ready = made && !linked;
    match random.below(12) {
        0..=3 if ready => {
            clear();
            std::fs::write(&path, random.of(&texts)).unwrap();
            chmod(&path, [0o644, 0o755, 0o600][random.below(3)]);
        }
        4 if ready => {
            clear();
            let target = random.of(&["a", "nowhere", "/", "b"]);
            symlink(target, &path).unwrap();
        }
        5 | 6 if ready => clear(),
        7 if ready => {
            clear();
            std::fs::create_dir(&path).unwrap();
        }
        8 => {
            let rules = random.of(&["*.log\nignored/\n", "", "*.log\n", "d/\n", "b\n", "*\n"]);
            std::fs::write(s.root.join(".gitignore"), rules).unwrap();
        }
        9 => {
            let rules = random.of(&["* text=auto\n", "", "* -text\n", "a ident\nb filter=x\n"]);
            std::fs::write(s.root.join(".gitattributes"), rules).unwrap();
        }
        10 => run(&s.root, &["add", "-A"]),
        _ => {
            let listed = git::output(&s.root, &["ls-files", "-z"], &[0]).unwrap();
            let listed = String::from_utf8(listed).unwrap();
            let files: Vec<&str> = listed.split_terminator('\0').collect();
            if !files.is_empty() {
                let flag = random.of(&[
                    "--skip-worktree",
                    "--assume-unchanged",
                    "--no-skip-worktree",
                ]);
                run(&s.root, &["update-index", flag, random.of(&files)]);
            }
        }
    }
}

/// Those of `paths` that a rule of git's ignores now.
fn by_rule(s: &Setup, paths: impl Iterator<Item = String>) -> HashSet<String> {
    let input: Vec<u8> = paths.flat_map(|p| [p.as_bytes(), b"\0"].concat()).collect();
    let ask = args(&["check-ignore", "--no-index", "-z", "--stdin"]);
    let out = git::run(&s.root, &ask, &input, &[0, 1], 1 << 20).unwrap();
    let out = String::from_utf8(out).unwrap();
    out.split_terminator('\0').map(str::to_owned).collect()
}

/// Random worktrees and random edits between a turn and its restore: what the plan says is all
/// that changes and is true, no file that was there at the turn is ever deleted, what differs is
/// listed or ignored, and an undo gives back every byte, mode and link.
#[test]
fn a_restore_and_its_undo_keep_every_byte_of_random_worktrees() {
    for seed in 1..=ROUNDS {
        let s = setup();
        run(&s.root, &["config", "filter.x.clean", "tr S X"]);
        let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        (0..15).for_each(|_| edit(&s, &mut random));
        s.take("s");
        let then = all(&s);
        let mut ignored = by_rule(&s, then.keys().cloned());
        (0..random.below(12)).for_each(|_| edit(&s, &mut random));
        let now = all(&s);
        ignored.extend(by_rule(&s, now.keys().cloned()));
        let plan = s.try_plan(&turn("s"), None).unwrap();
        let (list, kept) = listed(&plan);
        // One deleted and brought back by a name of another case comes last, as it stays.
        let told: HashMap<String, Option<RestoreChange>> = (kept.iter())
            .map(|(path, _)| (fold(&s, path), None))
            .chain(
                list.iter()
                    .map(|(path, change)| (fold(&s, path), Some(*change))),
            )
            .collect();
        let exact = |file: Option<&(u32, bool, Vec<u8>)>| {
            file.map(|(mode, link, bytes)| (mode & 0o111 != 0, *link, bytes.clone()))
        };
        for path in then.keys().chain(now.keys()) {
            let differs = exact(then.get(path)) != exact(now.get(path));
            let known = told.contains_key(path) || ignored.contains(path);
            assert!(
                !differs || known,
                "seed {seed}: {path} is not told: {told:?}"
            );
        }
        for (path, change) in &told {
            let deleted = *change == Some(Delete);
            assert!(
                !deleted || !then.contains_key(path),
                "seed {seed}: {path} was there"
            );
        }
        if list.is_empty() {
            continue;
        }
        let what = (&turn("s"), None);
        let done = s.run(what, &plan.token, &nobody).unwrap();
        let restored = all(&s);
        for path in now.keys().chain(restored.keys()) {
            let (told, is) = (told.get(path).copied().flatten(), restored.get(path));
            match told {
                Some(Delete) => assert_eq!(is, None, "seed {seed}: {path}"),
                Some(_) => assert_eq!(exact(is), exact(then.get(path)), "seed {seed}: {path}"),
                None => assert_eq!(is, now.get(path), "seed {seed}: {path} is not told"),
            }
        }
        s.undo(done.save).unwrap();
        assert_eq!(all(&s), now, "seed {seed}");
    }
}

const ROUNDS: u64 = 8;

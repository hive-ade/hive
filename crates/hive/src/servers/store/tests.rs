//! Unix only: the modes are checked.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;

use super::super::{Format, Get};
use super::*;

const HERE: Platform = Platform::DarwinArm64;

/// `rust`'s pin of `version`, whose archive's hash is `digit` repeated.
fn pin(version: &str, digit: &str) -> Pin {
    let get = Get {
        url: "https://registry.npmjs.org/a".into(),
        format: Format::TarGz,
        size: 1,
        unpacked: 100,
        sha256: digit.repeat(64),
        program: "bin/server".into(),
        team: None,
    };
    Pin {
        plugin: "rust".into(),
        name: "rust-analyzer".into(),
        version: version.into(),
        get: [(HERE, Download::try_from(get).unwrap())].into(),
    }
}

struct Fixture {
    tmp: tempfile::TempDir,
    store: Store,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::new(dir(&tmp.path().join("settings.json")));
        Self { tmp, store }
    }

    fn dir(&self) -> PathBuf {
        self.tmp.path().join("servers")
    }

    /// Unpacked files, whose program says `text`, in a new hidden folder.
    fn files(&self, text: &str) -> PathBuf {
        let files = self.store.staging().unwrap().join("files");
        fs::create_dir_all(files.join("bin")).unwrap();
        let program = files.join("bin/server");
        fs::write(&program, text).unwrap();
        fs::set_permissions(&program, PermissionsExt::from_mode(0o500)).unwrap();
        files
    }

    fn place(&self, pin: &Pin, text: &str) -> io::Result<()> {
        let files = self.files(text);
        let bytes = text.len() as u64;
        let placed = self
            .store
            .place((pin, HERE, &pin.get[&HERE]), &files, bytes);
        fs::remove_dir_all(files.parent().unwrap()).unwrap();
        placed
    }

    /// The folders of `rust`'s servers, and every hidden folder of the store.
    fn there(&self) -> (Vec<String>, usize) {
        let name = |path: PathBuf| path.file_name().unwrap().to_string_lossy().into_owned();
        let mut own: Vec<_> = folders(&self.dir().join("rust")).map(name).collect();
        own.sort();
        let store = self.dir();
        let hidden = folders(&store).filter(|path| name(path.clone()).starts_with('.'));
        (own, hidden.count())
    }

    fn text(&self) -> String {
        let lease = self.store.lease("rust").ok().unwrap();
        fs::read_to_string(lease.program()).unwrap()
    }
}

const ONE: &str = "darwin-arm64-111111111111";
const TWO: &str = "darwin-arm64-222222222222";

#[test]
fn a_server_is_placed_recorded_and_removed() {
    let at = Fixture::new();
    assert_eq!(at.store.installed("rust"), None);
    assert_eq!(at.store.lease("rust").err(), Some(Missing::NotInstalled));
    at.place(&pin("1", "1"), "one").unwrap();
    assert_eq!(at.there(), (vec![ONE.to_owned()], 0));
    let installed = Installed {
        name: "rust-analyzer".into(),
        version: "1".into(),
        folder: ONE.into(),
        program: "bin/server".into(),
        bytes: 3,
    };
    assert_eq!(at.store.installed("rust"), Some(installed.clone()));
    assert_eq!(at.store.all(), [("rust".into(), installed.clone())].into());
    // Another service reads the same; the record and the folders are the user's alone.
    assert_eq!(Store::new(at.dir()).installed("rust"), Some(installed));
    let mode = |path: &str| {
        let meta = fs::metadata(at.dir().join(path)).unwrap();
        meta.permissions().mode() & 0o777
    };
    assert_eq!(
        (mode(RECORD), mode(""), mode("rust")),
        (0o600, 0o700, 0o700)
    );
    let lease = at.store.lease("rust").ok().unwrap();
    assert_eq!(lease.folder(), at.dir().join("rust").join(ONE));
    assert_eq!(lease.program(), lease.folder().join("bin/server"));
    drop(lease);
    assert_eq!(at.there().0.len(), 1);

    assert!(at.store.remove("rust", false).unwrap());
    assert!(!at.dir().join("rust").exists());
    assert_eq!(at.there(), (vec![], 0));
    assert_eq!(
        (at.store.installed("rust"), at.store.left("rust")),
        (None, 0)
    );
    assert!(!at.store.remove("rust", false).unwrap());
}

#[test]
fn an_update_goes_beside_a_running_server_whose_files_go_with_it() {
    let at = Fixture::new();
    at.place(&pin("1", "1"), "one").unwrap();
    let first = at.store.lease("rust").ok().unwrap();
    let second = at.store.lease("rust").ok().unwrap();
    at.place(&pin("2", "2"), "two").unwrap();
    assert_eq!(at.there(), (vec![ONE.to_owned(), TWO.to_owned()], 0));
    assert_eq!(at.text(), "two");
    drop(first);
    assert_eq!(fs::read_to_string(second.program()).unwrap(), "one");
    drop(second);
    assert_eq!(at.there(), (vec![TWO.to_owned()], 0));
    // None runs: the old one goes at once.
    at.place(&pin("3", "3"), "three").unwrap();
    assert_eq!(at.there().0, ["darwin-arm64-333333333333"]);
    assert_eq!(at.text(), "three");
}

#[test]
fn a_removed_server_still_running_keeps_its_files_until_it_ends() {
    let at = Fixture::new();
    at.place(&pin("1", "1"), "one").unwrap();
    let lease = at.store.lease("rust").ok().unwrap();
    assert!(at.store.remove("rust", false).unwrap());
    assert_eq!(at.store.lease("rust").err(), Some(Missing::NotInstalled));
    assert!(lease.program().exists());
    drop(lease);
    assert_eq!(at.there(), (vec![], 0));

    // Installed again meanwhile: its folder is in use again, and stays.
    at.place(&pin("1", "1"), "one").unwrap();
    let lease = at.store.lease("rust").ok().unwrap();
    at.store.remove("rust", false).unwrap();
    at.place(&pin("1", "1"), "again").unwrap();
    drop(lease);
    assert_eq!(at.text(), "again");
}

#[test]
fn a_damaged_server_is_told_and_installed_again() {
    let at = Fixture::new();
    at.place(&pin("1", "1"), "one").unwrap();
    let program = at.dir().join("rust").join(ONE).join("bin/server");
    // Not one that may run, a link, then none at all.
    fs::set_permissions(&program, PermissionsExt::from_mode(0o600)).unwrap();
    assert_eq!(at.store.lease("rust").err(), Some(Missing::Damaged));
    fs::remove_file(&program).unwrap();
    std::os::unix::fs::symlink("/bin/sh", &program).unwrap();
    assert_eq!(at.store.lease("rust").err(), Some(Missing::Damaged));
    fs::remove_file(&program).unwrap();
    assert_eq!(at.store.lease("rust").err(), Some(Missing::Damaged));
    // One a power cut left without its bytes; Finder's own file is not one of them.
    let set = |text: &str| {
        fs::write(&program, text).unwrap();
        fs::set_permissions(&program, PermissionsExt::from_mode(0o700)).unwrap();
    };
    set("on");
    assert_eq!(at.store.lease("rust").err(), Some(Missing::Damaged));
    set("one");
    fs::write(program.with_file_name(".DS_Store"), "Finder's").unwrap();
    assert!(at.store.lease("rust").is_ok());
    at.place(&pin("1", "1"), "two").unwrap();
    assert_eq!((at.text(), at.there().1), ("two".into(), 0));
}

#[test]
fn an_install_that_cannot_be_recorded_leaves_everything_as_it_was() {
    let at = Fixture::new();
    at.place(&pin("1", "1"), "one").unwrap();
    // Without its program, nothing is moved.
    let files = at.store.staging().unwrap();
    let two = pin("2", "2");
    let placed = at.store.place((&two, HERE, &two.get[&HERE]), &files, 0);
    assert_eq!(placed.unwrap_err().to_string(), "its program is not there");
    fs::remove_dir(&files).unwrap();
    // The files gone in between: neither the update nor the same build again.
    let record = fs::read(at.dir().join(RECORD)).unwrap();
    let blocked = at.dir().join(RECORD);
    fs::remove_file(&blocked).unwrap();
    fs::create_dir(&blocked).unwrap();
    // The record's place taken by a folder: it cannot be read, nor written over.
    for (version, digit) in [("2", "2"), ("1", "1")] {
        assert!(at.place(&pin(version, digit), "new").is_err());
        assert_eq!(at.there(), (vec![ONE.to_owned()], 0));
    }
    assert!(at.store.remove("rust", false).is_ok_and(|removed| !removed));
    fs::remove_dir(&blocked).unwrap();
    fs::write(&blocked, record).unwrap();
    assert_eq!(at.text(), "one");
}

#[test]
fn a_folder_that_cannot_be_moved_aside_fails_the_install() {
    let at = Fixture::new();
    let one = pin("1", "1");
    at.place(&one, "one").unwrap();
    let files = at.files("two");
    let lock = |folder: &Path, mode| {
        fs::set_permissions(folder, PermissionsExt::from_mode(mode)).unwrap();
    };
    // The same build again, the store not writable: the first is not moved, nor touched.
    lock(&at.dir(), 0o500);
    let placed = at.store.place((&one, HERE, &one.get[&HERE]), &files, 3);
    lock(&at.dir(), 0o700);
    assert_eq!(placed.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(at.text(), "one");

    // A removal that cannot delete says what is left; the next start tries again.
    let own = at.dir().join("rust");
    lock(&own, 0o500);
    assert!(at.store.remove("rust", false).unwrap());
    assert_eq!(
        (at.store.left("rust"), at.store.installed("rust")),
        (3, None)
    );
    lock(&own, 0o700);
    let next = Store::new(at.dir());
    next.sweep();
    assert_eq!((at.there(), next.left("rust")), ((vec![], 0), 0));
    // Installed again, nothing is left of it.
    at.place(&one, "one").unwrap();
    assert_eq!(at.store.left("rust"), 0);
}

#[test]
fn what_a_removal_moved_aside_but_could_not_delete_is_told() {
    let at = Fixture::new();
    at.place(&pin("1", "1"), "one").unwrap();
    // Its folder may be renamed; what is in it may not be deleted.
    let bin = at.dir().join("rust").join(ONE).join("bin");
    fs::set_permissions(&bin, PermissionsExt::from_mode(0o500)).unwrap();
    assert!(at.store.remove("rust", false).unwrap());
    assert_eq!((at.store.left("rust"), at.there()), (3, (vec![], 1)));
    let hidden = folders(&at.dir()).next().unwrap();
    fs::set_permissions(hidden.join("bin"), PermissionsExt::from_mode(0o700)).unwrap();
    at.store.sweep();
    assert_eq!(at.there(), (vec![], 0));
}

/// Every file and folder of `dir`, sorted, with the files' bytes.
fn tree(dir: &Path) -> Vec<(PathBuf, u64)> {
    let mut all = Vec::new();
    let mut pending = vec![dir.to_owned()];
    while let Some(at) = pending.pop() {
        for (path, meta) in entries(&at) {
            all.push((path.clone(), if meta.is_file() { meta.len() } else { 0 }));
            if meta.is_dir() {
                pending.push(path);
            }
        }
    }
    all.sort();
    all
}

/// The user's own folder, which a link in the store's place names: it looks just like a store.
fn theirs(at: &Fixture) -> PathBuf {
    let theirs = at.tmp.path().join("theirs");
    for folder in ["rust/src", ".get-1-1/files", "work/notes"].map(|f| theirs.join(f)) {
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("file"), "theirs").unwrap();
    }
    theirs
}

const LEFT_ALONE: &str = " is not a folder Hive made, so it is left alone";

#[test]
fn a_store_that_is_a_link_is_left_alone() {
    let at = Fixture::new();
    let theirs = theirs(&at);
    // A record there names a server, and one is damaged: neither is read nor moved aside.
    let one = serde_json::json!({"name": "x", "version": "1", "folder": "src",
        "program": "file", "bytes": 6});
    let good = serde_json::json!({"servers": {"rust": one}}).to_string();
    std::os::unix::fs::symlink(&theirs, at.dir()).unwrap();
    let pin = pin("1", "1");
    let files = at.tmp.path().join("files/bin");
    fs::create_dir_all(&files).unwrap();
    crate::program::write_program(&files.join("server"), "one");
    for record in [good.as_str(), "{"] {
        fs::write(theirs.join(RECORD), record).unwrap();
        let before = tree(&theirs);
        at.store.sweep();
        assert_eq!(
            (at.store.all().len(), at.store.installed("rust")),
            (0, None)
        );
        let what = (&pin, HERE, &pin.get[&HERE]);
        let placed = at.store.place(what, files.parent().unwrap(), 3);
        let refused = format!("{}{LEFT_ALONE}", at.dir().display());
        for why in [
            at.store.staging().unwrap_err(),
            placed.unwrap_err(),
            at.store.remove("rust", false).unwrap_err(),
        ] {
            assert_eq!(why.to_string(), refused);
        }
        let missing = at.store.lease("rust").err();
        assert_eq!(missing, Some(Missing::Refused(refused)));
        assert_eq!(tree(&theirs), before);
    }
    // Nor is a file in its place.
    fs::remove_file(at.dir()).unwrap();
    fs::write(at.dir(), "a file").unwrap();
    assert!(at.store.staging().is_err());
    // `~/.hive` itself may be a link: the store in it is a real folder.
    let linked = at.tmp.path().join("linked");
    std::os::unix::fs::symlink(&theirs, &linked).unwrap();
    assert!(Store::new(linked.join("servers")).staging().is_ok());
}

#[test]
fn a_plugins_folder_that_is_a_link_is_left_alone() {
    let at = Fixture::new();
    at.place(&pin("1", "1"), "one").unwrap();
    let theirs = theirs(&at);
    // With a folder of the very name the record has, held by a server since before.
    let lease = at.store.lease("rust").ok().unwrap();
    let own = at.dir().join("rust");
    fs::rename(own.join(ONE), theirs.join(ONE)).unwrap();
    fs::remove_dir(&own).unwrap();
    std::os::unix::fs::symlink(&theirs, &own).unwrap();
    let before = tree(&theirs);
    let refused = format!("{}{LEFT_ALONE}", own.display());
    let missing = at.store.lease("rust").err();
    assert_eq!(missing, Some(Missing::Refused(refused.clone())));
    for digit in ["1", "2"] {
        let placed = at.place(&pin(digit, digit), "new").unwrap_err();
        assert_eq!(placed.to_string(), refused);
    }
    let removed = at.store.remove("rust", false).unwrap_err();
    assert_eq!(removed.to_string(), refused);
    at.store.sweep();
    // Nor through the last lease on a folder waiting to go.
    let mut held = at.store.held();
    held.outdated.insert(lease.folder().to_owned());
    drop(held);
    drop(lease);
    assert_eq!(tree(&theirs), before);
    assert!(own.symlink_metadata().unwrap().is_symlink());
    // One further in: the version's own folder.
    fs::remove_file(&own).unwrap();
    fs::create_dir(&own).unwrap();
    std::os::unix::fs::symlink(theirs.join(ONE), own.join(ONE)).unwrap();
    let missing = at.store.lease("rust").err();
    let refused = format!("{}{LEFT_ALONE}", own.join(ONE).display());
    assert_eq!(missing, Some(Missing::Refused(refused)));
    assert!(at.store.remove("rust", false).unwrap());
    assert_eq!(tree(&theirs), before);
}

#[test]
fn a_hidden_folder_that_is_there_already_is_never_used() {
    let at = Fixture::new();
    let theirs = theirs(&at);
    let before = tree(&theirs);
    let staged = at.store.staging().unwrap();
    // The next names, planted: the tests of this process take some of them too.
    let name = staged.file_name().unwrap().to_string_lossy().into_owned();
    let (start, n) = name.rsplit_once('-').unwrap();
    let n: u64 = n.parse().unwrap();
    for next in n + 1..n + 2000 {
        let planted = at.dir().join(format!("{start}-{next}"));
        std::os::unix::fs::symlink(&theirs, planted).unwrap();
    }
    let refused = at.store.staging().unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(tree(&theirs), before);
}

#[test]
fn a_folder_is_deleted_without_holding_the_lock() {
    let at = Fixture::new();
    at.place(&pin("1", "1"), "one").unwrap();
    let lease = at.store.lease("rust").ok().unwrap();
    // As many files as an archive may have: enough to be seen while they are deleted.
    let own = at.dir().join("rust").join(ONE);
    for folder in 0..40 {
        let folder = own.join(format!("d{folder}"));
        fs::create_dir(&folder).unwrap();
        for file in 0..100 {
            fs::write(folder.join(format!("f{file}")), "").unwrap();
        }
    }
    at.store.remove("rust", false).unwrap();
    let dropping = std::thread::spawn(move || drop(lease));
    // Moved aside, and still there after the store answered: it did not wait for the deletion.
    let mut answered = 0;
    while !dropping.is_finished() {
        let going = at.there().1 == 1;
        at.store.installed("rust");
        answered += u32::from(going && at.there().1 == 1);
    }
    dropping.join().unwrap();
    assert!(answered > 0, "the store was held until its files were gone");
    assert_eq!(at.there(), (vec![], 0));
}

#[test]
fn a_start_deletes_what_the_last_service_left() {
    let at = Fixture::new();
    // Nothing there: nothing to do, and nothing made.
    at.store.sweep();
    assert!(!at.dir().exists());
    at.place(&pin("1", "1"), "one").unwrap();
    at.files("half");
    for left in [
        ".old-1-1/x",
        "rust/darwin-arm64-000000000000",
        "gone/linux-x64-1",
    ] {
        fs::create_dir_all(at.dir().join(left)).unwrap();
    }
    fs::write(at.dir().join("notes"), "a file is left alone").unwrap();
    at.store.sweep();
    assert_eq!(at.there(), (vec![ONE.to_owned()], 0));
    assert!(!at.dir().join("gone").exists());
    assert!(at.dir().join("notes").exists());
    assert_eq!(at.text(), "one");

    // A record that cannot be read names nothing: only the hidden folders go.
    let record = at.dir().join(RECORD);
    fs::remove_file(&record).unwrap();
    fs::create_dir(&record).unwrap();
    at.files("half");
    at.store.sweep();
    assert_eq!(at.there(), (vec![ONE.to_owned()], 0));
    fs::remove_dir(&record).unwrap();
    // One that is damaged was moved aside: nothing is installed.
    fs::write(&record, "{").unwrap();
    at.store.sweep();
    assert_eq!(at.there(), (vec![], 0));
    assert!(at.dir().join("installed.json.corrupt").exists());
}

#[test]
fn a_record_never_names_a_folder_outside_the_store() {
    let at = Fixture::new();
    let outside = at.tmp.path().join("outside/bin");
    fs::create_dir_all(&outside).unwrap();
    fs::copy("/bin/sh", outside.join("server")).unwrap();
    fs::create_dir_all(at.dir().join("rust")).unwrap();
    let good = ("rust", ONE, "bin/server");
    for (plugin, folder, program) in [
        ("rust", "../../outside", "bin/server"),
        ("rust", "a/b", "bin/server"),
        ("rust", ONE, "../../../outside/bin/server"),
        ("rust", ONE, "/bin/sh"),
        ("../outside", ONE, "bin/server"),
    ] {
        let json = |(plugin, folder, program): (&str, &str, &str)| {
            let one = serde_json::json!({
                "name": "x", "version": "1", "folder": folder, "program": program, "bytes": 1,
            });
            serde_json::json!({ "servers": { plugin: one } }).to_string()
        };
        fs::write(at.dir().join(RECORD), json((plugin, folder, program))).unwrap();
        assert_eq!(at.store.installed(plugin), None, "{folder} {program}");
        let missing = at.store.lease(plugin).err();
        assert_eq!(missing, Some(Missing::NotInstalled));
        fs::write(at.dir().join(RECORD), json(good)).unwrap();
        assert!(at.store.installed("rust").is_some());
    }
}

#[test]
fn a_records_name_and_version_are_shown_clean_and_short() {
    let at = Fixture::new();
    fs::create_dir_all(at.dir()).unwrap();
    let record = |name: &str, version: &str| {
        let one = serde_json::json!({
            "name": name, "version": version, "folder": ONE, "program": "bin/server", "bytes": 1,
        });
        let json = serde_json::json!({ "servers": { "rust": one } }).to_string();
        fs::write(at.dir().join(RECORD), json).unwrap();
        let read = at.store.installed("rust").unwrap();
        assert_eq!(at.store.all()["rust"], read);
        (read.name, read.version)
    };
    let clean = record("rust\u{202e}-analyzer\n", "2026\u{7}-01-01");
    assert_eq!(clean, ("rust-analyzer".into(), "2026-01-01".into()));
    let long = "x".repeat(65);
    let cut = format!("{}…", "x".repeat(63));
    assert_eq!(record(&long, &long), (cut.clone(), cut));
    let fits = "x".repeat(64);
    assert_eq!(record(&fits, &fits), (fits.clone(), fits));
}

#[test]
fn nothing_is_written_once_closed() {
    let at = Fixture::new();
    at.place(&pin("1", "1"), "one").unwrap();
    let files = at.files("two");
    at.store.close();
    let two = pin("2", "2");
    let placed = at.store.place((&two, HERE, &two.get[&HERE]), &files, 3);
    let refused = [
        placed.err(),
        at.store.staging().err(),
        at.store.remove("rust", false).err(),
    ];
    for refused in refused {
        assert_eq!(refused.unwrap().to_string(), "Hive is being uninstalled");
    }
    assert_eq!(at.there().0, [ONE]);
}

#[test]
fn a_removed_server_is_remembered_until_one_is_installed() {
    let at = Fixture::new();
    // Nothing to remove: nothing was.
    assert!(!at.store.remove("rust", false).unwrap());
    assert!(!at.store.removed("rust"));
    at.place(&pin("1", "1"), "one").unwrap();
    assert!(!at.store.removed("rust"));
    at.store.remove("rust", false).unwrap();
    assert!(at.store.removed("rust"));
    assert!(!at.store.removed("deno"));
    // Across starts too.
    let next = Store::new(at.dir());
    next.sweep();
    assert!(next.removed("rust"));
    at.place(&pin("2", "2"), "two").unwrap();
    assert!(!at.store.removed("rust"));
    // A name that is no plugin's is not kept.
    let record = r#"{"servers": {}, "removed": ["../x", "rust"]}"#;
    fs::write(at.dir().join(RECORD), record).unwrap();
    let next = Store::new(at.dir());
    assert!(next.removed("rust") && !next.removed("../x"));
}

#[test]
fn a_removal_that_stopped_the_first_install_is_remembered() {
    let at = Fixture::new();
    assert!(!at.store.remove("rust", true).unwrap());
    assert!(at.store.removed("rust"));
    let mode = fs::metadata(at.dir()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

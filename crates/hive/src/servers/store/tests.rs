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
        version: "1".into(),
        folder: ONE.into(),
        program: "bin/server".into(),
        bytes: 3,
    };
    assert_eq!(at.store.installed("rust"), Some(installed.clone()));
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

    assert!(at.store.remove("rust").unwrap());
    assert!(!at.dir().join("rust").exists());
    assert_eq!(at.there(), (vec![], 0));
    assert_eq!(
        (at.store.installed("rust"), at.store.left("rust")),
        (None, 0)
    );
    assert!(!at.store.remove("rust").unwrap());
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
    assert!(at.store.remove("rust").unwrap());
    assert_eq!(at.store.lease("rust").err(), Some(Missing::NotInstalled));
    assert!(lease.program().exists());
    drop(lease);
    assert_eq!(at.there(), (vec![], 0));

    // Installed again meanwhile: its folder is in use again, and stays.
    at.place(&pin("1", "1"), "one").unwrap();
    let lease = at.store.lease("rust").ok().unwrap();
    at.store.remove("rust").unwrap();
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
    assert!(at.store.remove("rust").is_ok_and(|removed| !removed));
    fs::remove_dir(&blocked).unwrap();
    fs::write(&blocked, record).unwrap();
    assert_eq!(at.text(), "one");
}

#[test]
fn a_folder_that_cannot_be_moved_aside_fails_the_install() {
    let at = Fixture::new();
    at.place(&pin("1", "1"), "one").unwrap();
    let own = at.dir().join("rust");
    let files = at.files("two");
    fs::set_permissions(&own, PermissionsExt::from_mode(0o500)).unwrap();
    let one = pin("1", "1");
    let placed = at.store.place((&one, HERE, &one.get[&HERE]), &files, 3);
    assert_eq!(placed.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    // A removal that cannot delete says what is left; the next start tries again.
    assert!(at.store.remove("rust").unwrap());
    assert_eq!(
        (at.store.left("rust"), at.store.installed("rust")),
        (3, None)
    );
    fs::set_permissions(&own, PermissionsExt::from_mode(0o700)).unwrap();
    let next = Store::new(at.dir());
    next.sweep();
    assert_eq!((at.there(), next.left("rust")), ((vec![], 0), 0));
    // Installed again, nothing is left of it.
    at.place(&one, "one").unwrap();
    assert_eq!(at.store.left("rust"), 0);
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
                "version": "1", "folder": folder, "program": program, "bytes": 1,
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
        at.store.remove("rust").err(),
    ];
    for refused in refused {
        assert_eq!(refused.unwrap().to_string(), "Hive is being uninstalled");
    }
    assert_eq!(at.there().0, [ONE]);
}

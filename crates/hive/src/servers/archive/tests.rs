//! Unix only: the modes are checked.
#![cfg(unix)]

use std::io::Cursor;
use std::os::unix::fs::PermissionsExt;

use flate2::Compression;
use flate2::write::GzEncoder;
use proptest::prelude::*;
use proptest::test_runner::RngSeed;
use zip::write::SimpleFileOptions;

use super::super::Get;
use super::*;

const URL: &str = "https://registry.npmjs.org/a";

fn gz(bytes: &[u8]) -> Vec<u8> {
    let mut out = GzEncoder::new(Vec::new(), Compression::fast());
    out.write_all(bytes).unwrap();
    out.finish().unwrap()
}

/// One entry of a tar: its name as raw bytes (no writer's checks), its type, its link and its
/// bytes.
type Entry<'a> = (&'a [u8], tar::EntryType, &'a [u8], &'a [u8]);

fn file<'a>(name: &'a str, bytes: &'a [u8]) -> Entry<'a> {
    (name.as_bytes(), tar::EntryType::Regular, b"", bytes)
}

fn tar_of(entries: &[Entry]) -> Vec<u8> {
    let mut out = tar::Builder::new(Vec::new());
    for (name, kind, link, bytes) in entries {
        let mut header = tar::Header::new_ustar();
        // Written by hand: the crate's own setters refuse a hostile name.
        let old = header.as_old_mut();
        old.name[..name.len()].copy_from_slice(name);
        old.linkname[..link.len()].copy_from_slice(link);
        header.set_entry_type(*kind);
        header.set_size(bytes.len() as u64);
        header.set_mode(0o777);
        header.set_cksum();
        out.append(&header, *bytes).unwrap();
    }
    out.into_inner().unwrap()
}

fn zip_of(entries: &[(&str, u32, &[u8])]) -> Vec<u8> {
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, mode, bytes) in entries {
        let options = SimpleFileOptions::default().unix_permissions(*mode);
        if name.ends_with('/') {
            out.add_directory(*name, options).unwrap();
        } else {
            out.start_file(*name, options).unwrap();
            out.write_all(bytes).unwrap();
        }
    }
    out.finish().unwrap().into_inner()
}

/// The download of `bytes`, whose program is `bin/server`, of at most `unpacked` bytes.
fn download(format: Format, bytes: &[u8], unpacked: u64) -> Download {
    let program = match format {
        Format::Gz => "server",
        _ => "bin/server",
    };
    let sha256 = Sha256::digest(bytes);
    Download::try_from(Get {
        url: URL.into(),
        format,
        size: bytes.len() as u64,
        unpacked,
        sha256: sha256.iter().map(|b| format!("{b:02x}")).collect(),
        program: program.into(),
        team: None,
    })
    .unwrap()
}

/// Unpacks `bytes` as `download` says, into `files` of a new folder.
fn unpacked(bytes: &[u8], download: &Download) -> (tempfile::TempDir, Result<u64, ServerFailure>) {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("archive");
    std::fs::write(&path, bytes).unwrap();
    let mut file = File::open(&path).unwrap();
    let done = unpack(&mut file, download, &tmp.path().join("files"));
    (tmp, done)
}

/// Why `bytes` are refused, without the sentence around it.
fn why(format: Format, bytes: &[u8]) -> String {
    let (_tmp, done) = unpacked(bytes, &download(format, bytes, 1000));
    let failed = done.unwrap_err();
    assert_eq!(failed.kind, Kind::Archive, "{failed:?}");
    let message = failed.message.strip_suffix('.').unwrap().to_owned();
    message
        .strip_prefix("The download was refused and deleted: ")
        .unwrap()
        .to_owned()
}

fn tar_why(entries: &[Entry]) -> String {
    why(Format::TarGz, &gz(&tar_of(entries)))
}

fn mode(path: PathBuf) -> u32 {
    std::fs::symlink_metadata(path)
        .unwrap()
        .permissions()
        .mode()
        & 0o7777
}

#[test]
fn a_gz_is_its_program() {
    let bytes = gz(b"#!program");
    let (tmp, done) = unpacked(&bytes, &download(Format::Gz, &bytes, 9));
    assert_eq!(done, Ok(9));
    let files = tmp.path().join("files");
    assert_eq!(std::fs::read(files.join("server")).unwrap(), b"#!program");
    assert_eq!(mode(files.join("server")), 0o500);
    assert_eq!(mode(files), 0o700);
}

#[test]
fn a_tar_and_a_zip_give_files_and_folders_with_hives_modes() {
    let folder = |name: &'static [u8]| (name, tar::EntryType::Directory, &b""[..], &b""[..]);
    let tar = gz(&tar_of(&[
        folder(b"bin/"),
        file("bin/server", b"run"),
        file("lib/a/b.d.ts", b"types"),
        // Listed after what is in it, and without its slash.
        folder(b"lib"),
    ]));
    let zip = zip_of(&[
        ("bin/", 0o755, b""),
        ("bin/server", 0o4777, b"run"),
        ("lib/a/b.d.ts", 0o777, b"types"),
    ]);
    for (format, bytes) in [(Format::TarGz, tar), (Format::Zip, zip)] {
        let (tmp, done) = unpacked(&bytes, &download(format, &bytes, 8));
        assert_eq!(done, Ok(8), "{format:?}");
        let files = tmp.path().join("files");
        assert_eq!(std::fs::read(files.join("bin/server")).unwrap(), b"run");
        assert_eq!(std::fs::read(files.join("lib/a/b.d.ts")).unwrap(), b"types");
        // Never the archive's own modes (a set-uid bit, a file others write).
        assert_eq!(mode(files.join("bin/server")), 0o500);
        assert_eq!(mode(files.join("lib/a/b.d.ts")), 0o400);
        for folder in ["", "bin", "lib", "lib/a"] {
            assert_eq!(mode(files.join(folder)), 0o700, "{folder}");
        }
    }
}

#[test]
fn another_file_is_not_unpacked() {
    let bytes = gz(b"program");
    let named = download(Format::Gz, &bytes, 100);
    let mut flipped = bytes.clone();
    *flipped.last_mut().unwrap() ^= 1;
    let longer = [&bytes[..], b"x"].concat();
    for other in [&flipped[..], &longer, &bytes[1..], b""] {
        let (tmp, done) = unpacked(other, &named);
        assert_eq!(done, Err(mismatch()));
        assert!(!tmp.path().join("files").exists());
    }
    assert_eq!(mismatch().kind, Kind::Mismatch);
    assert_eq!(
        mismatch().message,
        "The download is not the file Hive's list names. It was deleted."
    );
}

#[test]
fn an_archive_that_cannot_be_read_is_the_disks_failure() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("archive");
    // Open for writing only.
    let mut file = File::create(&path).unwrap();
    file.write_all(b"x").unwrap();
    let named = download(Format::Gz, b"x", 1);
    let failed = unpack(&mut file, &named, &tmp.path().join("files")).unwrap_err();
    assert_eq!(failed.kind, Kind::Disk);
    assert!(failed.message.starts_with("The download cannot be read: "));
}

#[test]
fn a_link_a_device_or_a_pipe_refuses_the_whole_archive() {
    use tar::EntryType as T;
    for kind in [
        T::Symlink,
        T::Link,
        T::Char,
        T::Block,
        T::Fifo,
        T::XGlobalHeader,
    ] {
        let why = tar_why(&[file("bin/server", b"run"), (b"bin/x", kind, b"/etc", b"")]);
        assert_eq!(why, "bin/x is a link or a device, not a file", "{kind:?}");
    }
    // The reader itself refuses one that is said to be sparse, in this header.
    let sparse = [(&b"bin/x"[..], T::GNUSparse, &b""[..], &b""[..])];
    assert!(tar_why(&sparse).starts_with("its archive is damaged ("));
    // The classic: a link to a folder outside, then a file through it.
    let through = [
        (&b"out"[..], T::Symlink, &b"/tmp"[..], &b""[..]),
        file("out/x", b"x"),
    ];
    assert_eq!(tar_why(&through), "out is a link or a device, not a file");

    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    zip.add_symlink("bin/x", "/etc", options).unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    assert_eq!(
        why(Format::Zip, &bytes),
        "bin/x is a link or a device, not a file"
    );
}

#[test]
fn a_name_out_of_its_folder_refuses_the_whole_archive() {
    let outside = |name: &str| format!("{name:?} is not a path inside its folder");
    for name in ["/etc/x", "../x", "a/../../x", "a/./x", "./x", "a//x", ".."] {
        assert_eq!(tar_why(&[file(name, b"x")]), outside(name));
        let zip = zip_of(&[(name, 0o644, b"x")]);
        assert_eq!(why(Format::Zip, &zip), outside(name));
    }
    let folder = (&b"../"[..], tar::EntryType::Directory, &b""[..], &b""[..]);
    assert_eq!(tar_why(&[folder]), outside(".."));
    for name in [&b"a\\..\\x"[..], b"c:x", b"a\x1bx", b"a\x7f", b"\xffx"] {
        let entry = (name, tar::EntryType::Regular, &b""[..], &b""[..]);
        assert!(tar_why(&[entry]).ends_with(" is not a plain name"));
    }
}

#[test]
fn two_names_that_are_one_somewhere_refuse_the_whole_archive() {
    let twice = [file("a/x", b"1"), file("a/x", b"2")];
    assert_eq!(tar_why(&twice), "a/x is there twice");
    let case = [file("a/x", b"1"), file("a/X", b"2")];
    assert_eq!(tar_why(&case), "a/x and a/X differ only in case");
    // In a folder's name, too.
    let folders = [file("lib/x", b"1"), file("LIB/y", b"2")];
    assert_eq!(tar_why(&folders), "lib and LIB differ only in case");
    // A file where a folder is, both ways.
    let under = [file("a", b"1"), file("a/x", b"2")];
    assert_eq!(tar_why(&under), "a is there twice");
    let over = [file("a/x", b"1"), file("a", b"2")];
    assert_eq!(tar_why(&over), "a is there twice");
    let folder = (&b"a/"[..], tar::EntryType::Directory, &b""[..], &b""[..]);
    assert_eq!(tar_why(&[folder, folder]), "a is there twice");
    assert_eq!(
        tar_why(&[folder, file("a/x", b"1"), folder]),
        "a is there twice"
    );
    // Composed and decomposed: one name on APFS. Neither is ASCII.
    for name in ["caf\u{e9}", "cafe\u{301}"] {
        assert_eq!(
            tar_why(&[file(name, b"1")]),
            format!("{name} is not a plain name")
        );
    }

    // A zip's writer refuses a repeated name, so one is made of two that differ.
    let mut zip = zip_of(&[("a/x", 0o644, b"1"), ("a/y", 0o644, b"2")]);
    for at in 0..zip.len() - 3 {
        if &zip[at..at + 3] == b"a/y" {
            zip[at + 2] = b'x';
        }
    }
    assert_eq!(why(Format::Zip, &zip), "a name is there twice");
}

#[test]
fn a_bomb_is_stopped() {
    // More bytes than the list says, in one file or in all.
    let bomb = gz(&vec![0; 100_000]);
    let (tmp, done) = unpacked(&bomb, &download(Format::Gz, &bomb, 99_999));
    let over = "it unpacks to more bytes than Hive's list says";
    assert!(done.unwrap_err().message.contains(over));
    assert!(tmp.path().join("files/server").metadata().unwrap().len() < 100_000);
    let (_tmp, done) = unpacked(&bomb, &download(Format::Gz, &bomb, 100_000));
    assert_eq!(done, Ok(100_000));
    let half = [0; 600];
    assert_eq!(tar_why(&[file("a", &half), file("b", &half)]), over);
    let zip = zip_of(&[("a", 0o644, &half), ("b", 0o644, &half)]);
    assert_eq!(why(Format::Zip, &zip), over);

    // More files and folders than fit: the folders in a name count.
    let names: Vec<String> = (0..ENTRIES).map(|n| format!("d/{n}")).collect();
    let many: Vec<Entry> = names.iter().map(|name| file(name, b"")).collect();
    let too_many = "it has more than 512 files and folders";
    assert_eq!(tar_why(&many), too_many);
    assert_eq!(
        tar_why(&many[..ENTRIES - 1]),
        "there is no bin/server in it"
    );

    // Headers without end: a long name's bytes are the tar's, never a file's.
    let long = vec![b'a'; usize::try_from(TAR_EXTRA).unwrap() + 2000];
    let entry = (&b"x"[..], tar::EntryType::GNULongName, &b""[..], &long[..]);
    let why = tar_why(&[entry, file("bin/server", b"run")]);
    assert!(why.starts_with("its archive is damaged ("), "{why}");
}

#[test]
fn a_damaged_archive_is_refused() {
    let tar = gz(&tar_of(&[file("bin/server", &[7; 900])]));
    let zip = zip_of(&[("bin/server", 0o755, &[7; 900])]);
    let mut broken = zip.clone();
    // Its contents, past the local header.
    broken[45] ^= 0xff;
    for (format, bytes) in [
        (Format::Gz, &b"not a gz"[..]),
        (Format::TarGz, b"not a gz"),
        (Format::TarGz, &tar[..tar.len() / 2]),
        (Format::TarGz, &gz(&[b'x'; 2000])),
        (Format::Zip, b"not a zip"),
        (Format::Zip, &zip[..zip.len() - 10]),
        (Format::Zip, &broken),
    ] {
        let why = why(format, bytes);
        assert!(why.starts_with("its archive is damaged ("), "{why}");
    }
}

#[test]
fn an_archive_without_its_program_is_refused() {
    let no_program = "there is no bin/server in it";
    assert_eq!(tar_why(&[file("bin/other", b"x")]), no_program);
    let folder = (
        &b"bin/server"[..],
        tar::EntryType::Directory,
        &b""[..],
        &b""[..],
    );
    assert_eq!(tar_why(&[folder]), no_program);
    assert_eq!(why(Format::Zip, &zip_of(&[])), no_program);
}

#[test]
fn what_cannot_be_written_says_the_space_it_needs() {
    let bytes = gz(b"program");
    let named = download(Format::Gz, &bytes, 1_500_000);
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("archive");
    std::fs::write(&path, &bytes).unwrap();
    // Its folder is there already: never unpacked over another's files.
    std::fs::create_dir(tmp.path().join("files")).unwrap();
    let mut file = File::open(&path).unwrap();
    let failed = unpack(&mut file, &named, &tmp.path().join("files")).unwrap_err();
    assert_eq!(failed.kind, Kind::Disk);
    let message = failed.message;
    assert!(
        message.starts_with("It could not be written: "),
        "{message}"
    );
    assert!(
        message.ends_with(". It needs 2 MB of free space."),
        "{message}"
    );
}

#[test]
fn an_encrypted_zip_is_refused() {
    let mut bytes = zip_of(&[("bin/server", 0o755, b"x")]);
    // The first bit of the flags, in the file's own header and in the zip's list of files.
    let list = bytes.windows(4).position(|at| at == b"PK\x01\x02").unwrap();
    bytes[6] |= 1;
    bytes[list + 8] |= 1;
    let why = why(Format::Zip, &bytes);
    assert!(why.contains("Password required"), "{why}");
}

#[test]
fn a_folder_deleted_meanwhile_is_never_made_again() {
    // The next service's start deleted it: the child that outlived the last one cannot go on.
    let tmp = tempfile::tempdir().unwrap();
    let bytes = gz(b"");
    let named = download(Format::TarGz, &bytes, 100);
    let gone = tmp.path().join("staging/files");
    let refused = Tree::new(&gone, &named).err().unwrap();
    assert_eq!(refused.kind, Kind::Disk);
    let into = tmp.path().join("files");
    let mut tree = Tree::new(&into, &named).unwrap();
    tree.file(b"a/b/x", &mut &b"1"[..]).unwrap();
    std::fs::remove_dir_all(&into).unwrap();
    for name in [&b"x"[..], b"a/y", b"c/d/z"] {
        let failed = tree.file(name, &mut &b"1"[..]).unwrap_err();
        assert_eq!(failed.kind, Kind::Disk);
    }
    assert_eq!(tree.folder(b"e/").unwrap_err().kind, Kind::Disk);
    assert!(!into.exists());
}

#[test]
fn a_path_has_limits() {
    let long = "a".repeat(PATH_LIMIT);
    assert_eq!(path(long.as_bytes()), Ok(long.as_str()));
    let longer = path("a".repeat(PATH_LIMIT + 1).as_bytes()).unwrap_err();
    assert!(longer.ends_with(" is longer than 255 bytes"), "{longer}");
    let deep = "d/".repeat(DEPTH_LIMIT) + "x";
    assert_eq!(path(deep.as_bytes()), Ok(deep.as_str()));
    let deeper = path(("d/".repeat(DEPTH_LIMIT + 1) + "x").as_bytes()).unwrap_err();
    assert!(deeper.ends_with(" is more than 8 folders deep"), "{deeper}");
    // Its ends: a space and a tilde are plain.
    assert_eq!(path(b"a b~"), Ok("a b~"));
}

/// The same names on every run, so no run of the gates (nor a mutant's) differs from another, and
/// no file is written in the repository: a counterexample worth keeping becomes a test of its own.
fn same_every_run() -> ProptestConfig {
    ProptestConfig {
        cases: 512,
        failure_persistence: None,
        rng_seed: RngSeed::Fixed(38_21),
        ..ProptestConfig::default()
    }
}

proptest! {
    #![proptest_config(same_every_run())]

    /// Whatever a name is, a path accepted stays inside its folder and is itself.
    #[test]
    fn an_accepted_path_stays_inside_its_folder(
        name in prop_oneof![
            proptest::collection::vec(any::<u8>(), 0..300),
            "[a-zA-Z./\\\\: ]{0,40}".prop_map(String::into_bytes),
            r"(\.\.|\.|a|B|/){0,20}".prop_map(String::into_bytes),
        ]
    ) {
        if let Ok(accepted) = path(&name) {
            prop_assert_eq!(accepted.as_bytes(), &name[..]);
            let mut parts = 0;
            for part in Path::new(accepted).components() {
                prop_assert!(matches!(part, std::path::Component::Normal(_)));
                parts += 1;
            }
            // No part was dropped by the system's own reading of it.
            prop_assert_eq!(parts, accepted.split('/').count());
            prop_assert!(accepted.is_ascii() && !accepted.contains(['\\', ':', '\0']));
        }
    }

    /// Whatever names an archive has, no two accepted ones are the same on a disk that ignores
    /// case, and none is under a file.
    #[test]
    fn accepted_names_never_collide(
        names in proptest::collection::vec(("[aAbB](/[aAbB]){0,2}", any::<bool>()), 0..12)
    ) {
        let mut taken = Names::default();
        let mut files: Vec<String> = Vec::new();
        for (name, folder) in &names {
            if taken.add(name.as_bytes(), *folder).is_ok() && !folder {
                files.push(name.to_ascii_lowercase());
            }
        }
        for (at, file) in files.iter().enumerate() {
            for other in &files[at + 1..] {
                prop_assert_ne!(file, other);
                let under = |a: &str, b: &str| a.starts_with(&format!("{b}/"));
                prop_assert!(!under(other, file) && !under(file, other));
            }
        }
    }
}

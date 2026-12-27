use std::collections::BTreeMap;

use super::*;

type Map = BTreeMap<String, u32>;

fn map(pairs: &[(&str, u32)]) -> Map {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect()
}

fn aside(file: &std::path::Path) -> PathBuf {
    file.with_file_name(format!(
        "{}.corrupt",
        file.file_name().unwrap().to_string_lossy()
    ))
}

#[test]
fn a_value_is_saved_privately_and_read_back() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("hive/store.json");
    let store = JsonStore::<Map>::new(file.clone(), 4096);
    // Missing: none, and nothing said.
    assert_eq!(store.read(), None);
    assert_eq!(store.peek(), None);
    store.write(&map(&[("a", 1)])).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), r#"{"a":1}"#);
    assert_eq!(store.read(), Some(map(&[("a", 1)])));
    assert_eq!(store.peek(), Some(map(&[("a", 1)])));
    #[cfg(unix)]
    assert_eq!(
        crate::mode::of(&std::fs::metadata(&file).unwrap()) & 0o777,
        0o600
    );
    let pretty = JsonStore::<Map>::new(file.clone(), 4096).pretty();
    pretty.write(&map(&[("a", 1)])).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{\n  \"a\": 1\n}");
    assert_eq!(warnings(), Vec::<String>::new());
    assert!(!aside(&file).exists());
}

#[test]
fn nothing_past_the_cap_is_written() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("store.json");
    // `{"a":1}` is 7 bytes.
    let store = JsonStore::<Map>::new(file.clone(), 7);
    store.write(&map(&[("a", 1)])).unwrap();
    assert_eq!(store.read(), Some(map(&[("a", 1)])));
    let err = store.write(&map(&[("a", 10)])).unwrap_err();
    assert_eq!(err.to_string(), "store.json would be over 7 bytes");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), r#"{"a":1}"#);
}

#[test]
fn a_large_file_is_written_whole_or_not_at_all() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("large.json");
    let store = |limit| JsonStore::<Vec<u32>>::new(file.clone(), limit);
    store(8).write(&vec![1]).unwrap();
    // Of many buffers.
    let large = vec![1_234_567; 10_000];
    let size = serde_json::to_vec(&large).unwrap().len() as u64;
    let err = store(size - 1).write(&large).unwrap_err();
    let over = format!("large.json would be over {} bytes", size - 1);
    assert_eq!(err.to_string(), over);
    assert_eq!(store(8).read(), Some(vec![1]));
    // Nothing of it is left.
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    store(size).write(&large).unwrap();
    assert_eq!(store(size).read(), Some(large));
}

#[test]
fn what_is_capped_goes_on_when_flushed() {
    let mut kept = Vec::new();
    let mut capped = Capped {
        to: BufWriter::new(&mut kept),
        left: 2,
        over: "over".into(),
    };
    assert_eq!(capped.write(b"ab").unwrap(), 2);
    assert_eq!(capped.write(b"c").unwrap_err().to_string(), "over");
    assert!(capped.to.get_ref().is_empty());
    capped.flush().unwrap();
    assert_eq!(*capped.to.get_ref(), b"ab");
}

#[test]
fn a_bad_file_is_moved_aside_whole_and_said_once_without_its_content() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("store.json");
    let limit = 64;
    let secret = "s3cr3t";
    let cases = [
        // Not JSON.
        (format!("{{\"{secret}\"]"), "not JSON at line 1 column 10"),
        // Cut short.
        (format!("{{\"{secret}\":"), "cut short at line 1 column 10"),
        // A newer Hive's: the right JSON, another shape.
        (
            format!(r#"{{"a":{{"v":2,"{secret}":"x"}}}}"#),
            "not in the shape this Hive writes at line 1 column 5",
        ),
        // Over the cap, however valid.
        (
            format!(r#"{{"{secret}":1}}{}"#, " ".repeat(limit)),
            "over 64 bytes",
        ),
    ];
    for (bad, why) in cases {
        std::fs::write(&file, &bad).unwrap();
        let store = JsonStore::<Map>::new(file.clone(), limit as u64);
        assert_eq!(store.read(), None, "{bad}");
        // Kept as it was, out of the way; the next save starts afresh.
        assert_eq!(std::fs::read_to_string(aside(&file)).unwrap(), bad);
        assert!(!file.exists());
        let said = warnings();
        assert_eq!(
            said,
            [format!(
                "{} is ignored ({why}), moved to {}",
                file.display(),
                aside(&file).display()
            )]
        );
        assert!(!said[0].contains(secret));
        assert_eq!(store.read(), None);
        store.write(&map(&[("b", 2)])).unwrap();
        assert_eq!(store.read(), Some(map(&[("b", 2)])));
        assert_eq!(warnings(), Vec::<String>::new());
    }
}

#[test]
fn exactly_at_the_cap_is_read() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("store.json");
    std::fs::write(&file, r#"{"a":1}  "#).unwrap();
    assert_eq!(
        JsonStore::<Map>::new(file.clone(), 9).read(),
        Some(map(&[("a", 1)]))
    );
    assert_eq!(JsonStore::<Map>::new(file.clone(), 8).read(), None);
    assert!(aside(&file).exists());
}

#[test]
fn peeking_moves_nothing_and_says_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("store.json");
    std::fs::write(&file, "{").unwrap();
    let store = JsonStore::<Map>::new(file.clone(), 4096);
    assert_eq!(store.peek(), None);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{");
    assert_eq!(warnings(), Vec::<String>::new());
}

#[test]
fn a_file_that_cannot_be_moved_aside_is_kept_and_never_written_over() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("store.json");
    std::fs::write(&file, "x").unwrap();
    // A folder with something in it where the file would go.
    std::fs::create_dir(aside(&file)).unwrap();
    std::fs::write(aside(&file).join("keep"), "").unwrap();
    let store = JsonStore::<Map>::new(file.clone(), 4096);
    assert_eq!(store.read(), None);
    assert_eq!(store.read(), None);
    let said = warnings();
    assert_eq!(said.len(), 1, "{said:?}");
    let start = format!(
        "{} is not valid (not JSON at line 1 column 1) and cannot be moved aside (",
        file.display()
    );
    assert!(said[0].starts_with(&start), "{}", said[0]);
    assert!(
        said[0].ends_with("): nothing is saved over it"),
        "{}",
        said[0]
    );
    let err = store.write(&map(&[("a", 1)])).unwrap_err().to_string();
    assert!(
        err.starts_with("store.json is not valid (not JSON at line 1 column 1)"),
        "{err}"
    );
    assert!(err.ends_with("), so it is not written over"), "{err}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "x");
    // Once it can go, it goes, and saves are taken again.
    std::fs::remove_dir_all(aside(&file)).unwrap();
    assert_eq!(store.read(), None);
    assert_eq!(std::fs::read_to_string(aside(&file)).unwrap(), "x");
    assert_eq!(warnings().len(), 1);
    store.write(&map(&[("a", 1)])).unwrap();
    assert_eq!(store.read(), Some(map(&[("a", 1)])));
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_is_not_corrupt_and_never_written_over() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("store.json");
    std::fs::write(&file, r#"{"a":1}"#).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    let store = JsonStore::<Map>::new(file.clone(), 4096);
    if nix::unistd::geteuid().is_root() {
        // Root reads it all the same.
        assert_eq!(store.read(), Some(map(&[("a", 1)])));
        return;
    }
    assert_eq!(store.read(), None);
    assert_eq!(store.peek(), None);
    assert_eq!(store.read(), None);
    assert_eq!(
        warnings(),
        [format!(
            "{} cannot be read (Permission denied (os error 13)): nothing is saved over it",
            file.display()
        )]
    );
    assert_eq!(
        store.write(&map(&[("b", 2)])).unwrap_err().to_string(),
        "store.json cannot be read (Permission denied (os error 13)), so it is not written over"
    );
    assert!(!aside(&file).exists());
    // Readable again: read as it was, and saved over.
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(store.read(), Some(map(&[("a", 1)])));
    store.write(&map(&[("b", 2)])).unwrap();
    assert_eq!(store.peek(), Some(map(&[("b", 2)])));
    assert_eq!(warnings(), Vec::<String>::new());
}

#[test]
fn a_file_found_again_lifts_the_refusal() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("store.json");
    std::fs::write(&file, "{").unwrap();
    std::fs::create_dir(aside(&file)).unwrap();
    std::fs::write(aside(&file).join("keep"), "").unwrap();
    let store = JsonStore::<Map>::new(file.clone(), 4096);
    assert_eq!(store.read(), None);
    assert!(store.write(&map(&[])).is_err());
    // Fixed by hand: a peek that finds it valid, or missing, lets the next save through.
    std::fs::write(&file, r#"{"a":1}"#).unwrap();
    assert_eq!(store.peek(), Some(map(&[("a", 1)])));
    store.write(&map(&[("a", 2)])).unwrap();
    std::fs::write(&file, "{").unwrap();
    assert_eq!(store.read(), None);
    std::fs::remove_file(&file).unwrap();
    assert_eq!(store.peek(), None);
    store.write(&map(&[("a", 3)])).unwrap();
    assert_eq!(store.read(), Some(map(&[("a", 3)])));
    // Said once for the first block, once again for the second.
    assert_eq!(warnings().len(), 2);
}

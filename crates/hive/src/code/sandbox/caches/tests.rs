use std::os::unix::fs::symlink;

use super::*;

fn caches(limit: u64) -> (tempfile::TempDir, Caches) {
    let dir = tempfile::tempdir().unwrap();
    let caches = Caches::with(dir.path().join("servers"), limit);
    (dir, caches)
}

/// Waits (at most 60 s: thousands of folders take 10 on a busy disk) until nothing in `dir` is being deleted.
fn settled(dir: &Path) {
    let leaving = || folders(dir).any(|folder| name(&folder).starts_with(LEAVING));
    let still = |_: &usize| {
        std::thread::sleep(std::time::Duration::from_millis(10));
        leaving()
    };
    assert!((0..6000).take_while(still).count() < 6000, "never deleted");
}

/// How many entries `folder` holds.
fn held(folder: &Path) -> usize {
    fs::read_dir(folder).unwrap().count()
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|&name| name.to_owned()).collect()
}

#[test]
fn each_project_and_server_has_a_cache_of_its_own_which_only_the_user_opens() {
    let (dir, caches) = caches(LIMIT);
    let shop = caches
        .open("/dev/shop", "typescript", "typescript")
        .unwrap();
    let real = canonical(dir.path()).unwrap().join("servers");
    assert_eq!(
        shop,
        real.join(folder("/dev/shop")).join("typescript/typescript")
    );
    for made in [&shop, shop.parent().unwrap(), &real] {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(made.metadata().unwrap().permissions().mode() & 0o777, 0o700);
    }
    fs::write(shop.join("kept"), "x").unwrap();
    let others = [
        caches.open("/dev/site", "typescript", "typescript"),
        caches.open("/dev/shop", "python", "typescript"),
        caches.open("/dev/shop", "typescript", "json"),
    ];
    assert!(others.iter().all(|other| *other.as_ref().unwrap() != shop));
    // The same one again, with what it kept.
    let again = caches.open("/dev/shop", "typescript", "typescript");
    assert_eq!(again.unwrap(), shop);
    assert!(shop.join("kept").is_file());
}

#[test]
fn a_project_folder_that_is_another_projects_is_refused() {
    let (dir, caches) = caches(LIMIT);
    caches.open("/dev/shop", "python", "python").unwrap();
    let own = dir.path().join("servers").join(folder("/dev/shop"));
    fs::write(own.join(PROJECT), "/dev/other").unwrap();
    let refused = caches.open("/dev/shop", "python", "python").unwrap_err();
    assert_eq!(
        refused.to_string(),
        format!("{} is another project's", own.display())
    );
}

/// The server may write to its cache, so it may put a link to the user's files in its place: the
/// next server's limits are never drawn round what that names.
#[test]
fn what_a_server_puts_in_place_of_its_cache_is_no_cache() {
    let (dir, caches) = caches(LIMIT);
    let secret = dir.path().join("secret");
    fs::create_dir(&secret).unwrap();
    fs::write(secret.join("key"), "k").unwrap();
    let cache = caches.open("/dev/shop", "python", "python").unwrap();
    fs::remove_dir(&cache).unwrap();
    symlink(&secret, &cache).unwrap();
    assert_eq!(caches.open("/dev/shop", "python", "python").unwrap(), cache);
    assert!(cache.symlink_metadata().unwrap().is_dir());
    assert_eq!(held(&cache), 0);
    // A file too.
    fs::remove_dir(&cache).unwrap();
    fs::write(&cache, "x").unwrap();
    caches.open("/dev/shop", "python", "python").unwrap();
    assert!(cache.symlink_metadata().unwrap().is_dir());
    assert_eq!(fs::read(secret.join("key")).unwrap(), b"k");
}

#[test]
fn a_cache_past_its_limit_is_made_anew_and_a_link_in_it_counts_as_itself() {
    // Room for a folder and what it holds, at any size a disk gives a folder of a few names.
    let (dir, caches) = caches(3 * LEAST);
    assert_eq!(LIMIT, 268_435_456);
    let big = dir.path().join("big");
    fs::write(&big, vec![0; 64 << 10]).unwrap();
    let cache = caches.open("/dev/shop", "python", "python").unwrap();
    assert!(!caches.over(&cache));
    // A file, a folder and what it holds: each a block at least.
    fs::write(cache.join("a"), "x").unwrap();
    fs::create_dir(cache.join("sub")).unwrap();
    symlink(&big, cache.join("sub/link")).unwrap();
    assert!(!caches.over(&cache));
    caches.open("/dev/shop", "python", "python").unwrap();
    assert!(cache.join("a").is_file());
    fs::write(cache.join("sub/b"), "").unwrap();
    assert!(caches.over(&cache));
    caches.open("/dev/shop", "python", "python").unwrap();
    assert_eq!(held(&cache), 0);
    // One file larger than a block.
    fs::write(cache.join("a"), vec![0; 3 * 4096]).unwrap();
    assert!(!caches.over(&cache));
    fs::write(cache.join("a"), vec![0; 3 * 4096 + 1]).unwrap();
    assert!(caches.over(&cache));
    caches.clear(&cache);
    assert!(!cache.exists());
    settled(&dir.path().join("servers"));
    assert!(big.is_file());
}

#[test]
fn caches_go_with_their_project_and_their_plugin() {
    let (dir, caches) = caches(LIMIT);
    let keep = |projects: &[&str], plugins: &[&str]| caches.keep(&set(projects), &set(plugins));
    // Nothing made yet.
    keep(&[], &[]);
    let open = |project: &str, plugin: &str| caches.open(project, plugin, "x").unwrap();
    let shop = [open("/dev/shop", "python"), open("/dev/shop", "deno")];
    let site = open("/dev/site", "python");
    // What a service that ended was deleting.
    let left = dir.path().join("servers/.old-1-1");
    fs::create_dir(&left).unwrap();
    keep(&["/dev/shop", "/dev/site"], &["python", "deno"]);
    assert!(shop[0].is_dir() && shop[1].is_dir() && site.is_dir());
    settled(&dir.path().join("servers"));
    assert!(!left.exists());
    keep(&["/dev/shop", "/dev/site"], &["python"]);
    assert!(shop[0].is_dir() && !shop[1].exists() && site.is_dir());
    keep(&["/dev/shop"], &["python"]);
    assert!(shop[0].is_dir() && !site.exists());
    keep(&[], &["python"]);
    settled(&dir.path().join("servers"));
    assert_eq!(held(&dir.path().join("servers")), 0);
}

/// Nothing a server does to its cache keeps it from being counted or deleted: what cannot be
/// counted is past the limit, and what is deleted is what the cache holds, never what a link in it
/// or in its place names.
#[test]
fn a_cache_that_cannot_be_counted_is_past_its_limit_and_still_goes() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, caches) = caches(LIMIT);
    let shut = |path: &Path| fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
    let open = || caches.open("/dev/shop", "python", "python").unwrap();
    let cache = open();
    fs::create_dir_all(cache.join("a/b")).unwrap();
    fs::write(cache.join("a/b/c"), "x").unwrap();
    assert!(!caches.over(&cache));
    // A folder in it, then itself.
    shut(&cache.join("a/b"));
    assert!(caches.over(&cache));
    assert_eq!(held(&open()), 0);
    shut(&cache);
    assert!(caches.over(&cache));
    assert_eq!(held(&open()), 0);
    // A link in its place, to a folder that would be within the limit.
    let other = dir.path().join("other");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("key"), "k").unwrap();
    fs::remove_dir(&cache).unwrap();
    symlink(&other, &cache).unwrap();
    assert!(caches.over(&cache));
    caches.clear(&cache);
    assert!(cache.symlink_metadata().is_err());
    // None is within it.
    assert!(!caches.over(&cache));
    // Thousands of folders in one another, further than a path reaches.
    let cache = open();
    crate::delete::tests::deep(&cache, 13_000);
    assert!(caches.over(&cache));
    open();
    settled(&dir.path().join("servers"));
    assert_eq!(fs::read(other.join("key")).unwrap(), b"k");
}

/// A flag of macOS's keeps a folder where it is, and what is in it.
#[cfg(target_os = "macos")]
#[test]
fn a_cache_its_server_made_unchangeable_goes_too() {
    let (dir, caches) = caches(LIMIT);
    let cache = caches.open("/dev/shop", "python", "python").unwrap();
    fs::write(cache.join("kept"), "x").unwrap();
    for path in [cache.join("kept"), cache.clone()] {
        let set = std::process::Command::new("/usr/bin/chflags")
            .arg("uchg")
            .arg(path)
            .status();
        assert!(set.unwrap().success());
    }
    caches.clear(&cache);
    assert!(!cache.exists());
    settled(&dir.path().join("servers"));
}

#[test]
fn a_cache_that_cannot_be_deleted_is_not_used_and_the_next_one_goes() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, caches) = caches(LIMIT);
    let cache = caches.open("/dev/shop", "python", "python").unwrap();
    fs::remove_dir(&cache).unwrap();
    fs::write(&cache, "x").unwrap();
    let above = cache.parent().unwrap();
    let mode = |mode| fs::set_permissions(above, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o500);
    let refused = caches.open("/dev/shop", "python", "python").unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
    caches.clear(&cache);
    mode(0o700);
    assert!(cache.is_file());
    // The one that deletes goes on past what it cannot, or is asked twice, and ends.
    let next = dir.path().join("next");
    fs::create_dir(&next).unwrap();
    let folders = [cache.clone(), next.clone(), next.clone()].into();
    let leaving = Mutex::new(Leaving {
        folders,
        runs: true,
    });
    work(&leaving);
    assert!(cache.is_file() && !next.exists());
    let leaving = lock(&leaving);
    assert!(!leaving.runs && leaving.folders.is_empty());
}

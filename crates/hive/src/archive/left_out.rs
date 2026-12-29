//! What a worktree's folder holds that its archive does not ([`super`]), found by reading the
//! folder itself: git's own listings say nothing of a `.git` among files it tracks, of what is
//! under a submodule that is not checked out, or of what is no file. So everything there is
//! either in the archive's tree or here.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::fs::Metadata;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Instant;

use hive_protocol::KeptFile;

use super::save::names;
use crate::disk_use::Bounds;
use crate::git;
use crate::snapshot::set_aside;

const IGNORED: &str = "git ignores it";
const NESTED: &str = "a repository of its own: only the commit git has for it here is kept";
const MODULE: &str = "a submodule's repository: commits and branches only it has are not kept";
const UNMADE: &str = "files where a submodule goes, which is not checked out";
const REPOSITORY: &str = "a repository among files of this one: git keeps nothing of it";
const SPECIAL: &str = "not a file: a socket, a pipe or a device";
const UNREAD: &str = "Hive cannot read it";
const ASIDE: &str = "a restore left it beside another file";
const OWN_REF: &str = "a ref of this worktree alone";
const TOO_MUCH: &str = "This worktree has more files than Hive can look at: past 2 million, or \
                        one minute, it could not tell what would be lost";
/// Most bytes of a submodule's `.git` file, which has one path.
const LINK: u64 = 8 << 10;
const ELSEWHERE: &str = "Hive could not look into every folder of this worktree";

/// What is not kept, as its folder spells it (a folder ends with `/`), and why.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Lost {
    pub name: Vec<u8>,
    pub why: &'static str,
}

impl Lost {
    pub fn shown(&self) -> KeptFile {
        KeptFile {
            path: crate::adapter::clip(&String::from_utf8_lossy(&self.name), 1000),
            why: self.why.to_owned(),
        }
    }
}

/// How much is still read of a worktree: the archives wait meanwhile.
pub(super) struct Walk {
    entries: u64,
    until: Instant,
}

impl Walk {
    pub fn new(bounds: Bounds) -> Self {
        Self {
            entries: bounds.entries,
            until: Instant::now() + bounds.time,
        }
    }

    /// One more file or folder; an error from the first one past the bounds on.
    fn step(&mut self) -> io::Result<()> {
        if self.entries == 0 || Instant::now() >= self.until {
            self.entries = 0;
            return Err(io::Error::other(TOO_MUCH));
        }
        self.entries -= 1;
        Ok(())
    }
}

/// The names of a tree that each file on the disk, by its device and its number, has.
type Found<'a> = HashMap<(u64, u64), Vec<&'a [u8]>>;

/// The names of a tree of git's.
#[derive(Debug, Default)]
pub(super) struct Tree {
    pub files: BTreeSet<Vec<u8>>,
    /// The repositories inside it, of which it has a commit's id.
    modules: HashSet<Vec<u8>>,
    /// Every folder with some of these.
    folders: HashSet<Vec<u8>>,
}

/// The folder of `name`, empty at the top, and what `name` is in it.
fn split(name: &[u8]) -> (&[u8], &[u8]) {
    let at = name.iter().rposition(|&b| b == b'/');
    at.map_or((b"", name), |at| (&name[..at], &name[at + 1..]))
}

/// Whether the disk may take the names `a` and `b`, of the same file, for one: another name of it
/// (a hard link) is no other spelling. Accents are not compared, so then it must have `one` name.
pub(super) fn alike(a: &[u8], b: &[u8], one: bool) -> bool {
    a.eq_ignore_ascii_case(b) || (one && !a.is_ascii() && !b.is_ascii())
}

fn join(folder: &[u8], name: &[u8]) -> Vec<u8> {
    match folder {
        b"" => name.to_vec(),
        _ => [folder, b"/", name].concat(),
    }
}

impl Tree {
    /// From `git ls-tree -r -z`: `<mode> <type> <id>`, a tab, the name.
    pub fn parse(listing: &[u8]) -> Self {
        let mut tree = Self::default();
        for entry in names(listing) {
            let tab = entry.iter().position(|&b| b == b'\t').unwrap_or_default();
            let (what, name) = (&entry[..tab], &entry[tab + 1..]);
            let mut folder = split(name).0;
            // Those over one that is there are there too.
            while !folder.is_empty() && tree.folders.insert(folder.to_vec()) {
                folder = split(folder).0;
            }
            match what.starts_with(b"160000") {
                true => tree.modules.insert(name.to_vec()),
                false => tree.files.insert(name.to_vec()),
            };
        }
        tree
    }

    fn has(&self, name: &[u8]) -> bool {
        self.files.contains(name) || self.modules.contains(name) || self.folders.contains(name)
    }

    /// Which names of the tree each file or folder in `at` has: the system may take another
    /// spelling (upper case, an accent in two characters) for the same.
    fn found(&self, at: &Path, walk: &mut Walk) -> io::Result<Found<'_>> {
        let mut found = Found::new();
        for name in (self.files.iter())
            .chain(&self.modules)
            .chain(&self.folders)
        {
            walk.step()?;
            let meta = at.join(git::os_string(name)).symlink_metadata();
            let is = meta.map_or((0, 0), |meta| (meta.dev(), meta.ino()));
            found.entry(is).or_default().push(name);
        }
        Ok(found)
    }

    /// Everything in the folder `at` that is not in the tree. A folder with nothing of the tree
    /// is named as one, and folders with nothing but folders in them are not.
    pub fn left_out(&self, at: &Path, walk: &mut Walk) -> io::Result<Vec<Lost>> {
        let mut lost = Vec::new();
        let mut found = None;
        // As the folder spells each, and as the tree does.
        let mut folders = vec![(Vec::new(), Vec::new())];
        while let Some((folder, in_tree)) = folders.pop() {
            let entries = std::fs::read_dir(at.join(git::os_string(&folder)));
            let entries = entries.map_err(|_| io::Error::other(ELSEWHERE))?;
            let here = entries
                .map(|entry| {
                    walk.step()?;
                    Ok(entry?.file_name().into_encoded_bytes())
                })
                .collect::<io::Result<HashSet<Vec<u8>>>>()?;
            for name in &here {
                let path = join(&folder, name);
                if path == b".git" {
                    continue;
                }
                let on_disk = at.join(git::os_string(&path));
                let meta = on_disk.symlink_metadata()?;
                let mut own = join(&in_tree, name);
                if !self.has(&own) {
                    let found = match &mut found {
                        Some(found) => found,
                        none => none.insert(self.found(at, walk)?),
                    };
                    let same = found.get(&(meta.dev(), meta.ino())).into_iter().flatten();
                    let one = meta.is_dir() || meta.nlink() == 1;
                    let other = |of: &&[u8]| {
                        let (over, last) = split(of);
                        over == in_tree && !here.contains(last) && alike(last, name, one)
                    };
                    own = same.copied().find(other).map_or(own, <[u8]>::to_vec);
                }
                if meta.is_dir() && self.folders.contains(&own) {
                    folders.push((path, own));
                } else if let Some(why) = self.why(&own, &on_disk, &meta, walk) {
                    let end: &[u8] = if meta.is_dir() { b"/" } else { b"" };
                    let name = [&path, end].concat();
                    lost.push(Lost { name, why });
                }
            }
        }
        // Past the bounds in a folder that was then named as one Hive cannot read.
        walk.step()?;
        lost.sort();
        Ok(lost)
    }

    /// Why `own`, which is `at` and no folder of the tree, is not kept; `None` when it is, or is
    /// nothing.
    fn why(&self, own: &[u8], at: &Path, meta: &Metadata, walk: &mut Walk) -> Option<&'static str> {
        let plain = meta.is_file() || meta.is_symlink();
        if plain && self.files.contains(own) {
            return None;
        }
        let repository = split(own).1.eq_ignore_ascii_case(b".git");
        let why = match meta.is_dir() {
            true if self.modules.contains(own) && at.join(".git").symlink_metadata().is_ok() => {
                return Some(NESTED);
            }
            true => match holds_files(at, walk) {
                Ok(false) => return None,
                Err(_) => return Some(UNREAD),
                Ok(true) if self.modules.contains(own) => UNMADE,
                Ok(true) => IGNORED,
            },
            false if !plain => SPECIAL,
            false if set_aside(own) => ASIDE,
            false => IGNORED,
        };
        Some(if repository { REPOSITORY } else { why })
    }
}

/// Whether the folder `at` has anything in it but folders.
fn holds_files(at: &Path, walk: &mut Walk) -> io::Result<bool> {
    let mut folders = vec![at.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder)? {
            walk.step()?;
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                return Ok(true);
            }
            folders.push(entry.path());
        }
    }
    Ok(false)
}

/// The submodules' repositories in `modules`, a worktree's own folder of `.git`, that no
/// submodule checked out in the worktree at `at` uses: `lost` names those already.
pub(super) fn modules(
    at: &Path,
    modules: &Path,
    lost: &[Lost],
    walk: &mut Walk,
) -> io::Result<Vec<Lost>> {
    let at = crate::paths::canonical(at)?;
    let mut files = crate::file::PlainFiles::new(&at)?;
    // `.git` is a file there: `gitdir: <path>`. Another program may have put anything in its
    // place since git read it: no link is followed, and no more than a path is read.
    let mut of = |lost: &Lost| {
        let folder = PathBuf::from(git::os_string(&lost.name));
        let mut link = files.open(&folder.join(".git")).ok()?;
        let link = git::read_limited(&mut link, LINK).ok()?;
        let link = git::os_string(link.strip_prefix(b"gitdir: ")?.trim_ascii_end());
        crate::paths::canonical(&at.join(folder).join(link)).ok()
    };
    let nested = lost.iter().filter(|lost| lost.why == NESTED);
    let used: HashSet<PathBuf> = nested.filter_map(&mut of).collect();
    let mut found = Vec::new();
    let mut folders = vec![modules.to_owned()];
    while let Some(folder) = folders.pop() {
        if folder.join("HEAD").exists() {
            let is = crate::paths::canonical(&folder)?;
            let name = folder.strip_prefix(modules).unwrap_or(&folder);
            let name = OsString::from(name.join("")).into_encoded_bytes();
            found.extend((!used.contains(&is)).then_some(Lost { name, why: MODULE }));
            continue;
        }
        let entries = match std::fs::read_dir(&folder) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            entries => entries?,
        };
        for entry in entries {
            walk.step()?;
            let entry = entry?;
            folders.extend(entry.file_type()?.is_dir().then(|| entry.path()));
        }
    }
    found.sort();
    Ok(found)
}

/// The refs of git's `listing` of those a worktree has for itself.
pub(super) fn refs(listing: &[u8]) -> impl Iterator<Item = Lost> {
    let refs = listing
        .split(|&b| b == b'\n')
        .filter(|name| !name.is_empty());
    refs.map(|name| Lost {
        name: name.to_vec(),
        why: OWN_REF,
    })
}

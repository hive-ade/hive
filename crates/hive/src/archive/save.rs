//! What an archive holds of a worktree ([`super`]), written and read with git, in a repository of
//! Hive's own ([`Scratch`]) that finds the project's objects as its alternate.
//!
//! Three commits, on the one the worktree was on (`git stash`'s way):
//!
//! - **staged:** the index as a tree;
//! - **files:** the worktree's files, tracked or not, but those git ignores. The blob of a file
//!   that is not as git would check it out is its exact bytes, whatever git makes of them (line
//!   endings, `$Id$`), also when git was told not to look at it;
//! - **modes:** the permissions of the files that differ from the index, when git keeps no such.
//!
//! No filter, hook or program of the repository runs here, but for [`Scratch::fill`]'s checkout of
//! what was staged, which is the user's own as `git worktree add`'s is.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use hive_protocol::KeptFile;

use super::{Look, TIME};
use crate::git::{self, Stdout};
use crate::snapshot::{Repo, Store, object_id, seed, set_aside};
use crate::worktree;

/// Most bytes of a listing of the worktree's files.
const LISTING: u64 = 256 << 20;
/// The files named as not kept; the others are counted.
const SHOWN: usize = 200;
/// The most files named on one command line, and the most bytes of their names.
const PATHS: usize = 500;
const PATHS_BYTES: usize = 64 << 10;
/// The refs of the bundle.
const FILES: &str = "refs/hive/files";
const STAGED: &str = "refs/hive/staged";
/// The one worktree of a scratch, as its indexes are named.
const ID: &str = "worktree";

const IGNORED: &str = "git ignores it";
const NESTED: &str = "a repository of its own: only which commit it is on is kept";
const UNREAD: &str = "Hive cannot read it";
const ASIDE: &str = "a restore left it beside another file";
const SPARSE: &str = "Its sparse checkout is not kept: it comes back with every file.";
const ELSEWHERE: &str = "Hive could not look into every folder of this worktree";
const GONE: &str = "The project no longer has the commits this archive builds on";

/// What a worktree holds now. Equal only while its files, their permissions, what is staged, its
/// commit and its branch are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Saved {
    pub head: String,
    pub branch: Option<String>,
    /// The commits of its files and of what was staged.
    pub files: String,
    pub staged: String,
    pub changed: u64,
    /// The tree of its files as `git add` makes it.
    whole: String,
}

/// A repository of Hive's to work in, removed once dropped.
pub(super) struct Scratch {
    pub dir: PathBuf,
    store: Store,
    repo: Repo,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn words<'a>(args: &[&'a str]) -> Vec<&'a OsStr> {
    args.iter().map(|&arg| OsStr::new(arg)).collect()
}

/// What `command` with `args` prints, given `input`, within [`TIME`].
fn said(mut command: Command, args: &[&OsStr], input: &[u8]) -> io::Result<Vec<u8>> {
    command.args(args);
    let keep = Stdout::Max(LISTING);
    git::limited(command, "git", args, input, &[0], keep, TIME)
}

/// The object id git printed.
fn id(out: &[u8]) -> io::Result<String> {
    let id = String::from_utf8_lossy(out.trim_ascii()).into_owned();
    let is = object_id(&id).then_some(id);
    is.ok_or_else(|| io::Error::other("git named no object"))
}

/// The names of a `-z` listing.
fn names(out: &[u8]) -> impl Iterator<Item = &[u8]> {
    out.split(|&b| b == 0).filter(|name| !name.is_empty())
}

fn set(out: &[u8]) -> HashSet<Vec<u8>> {
    names(out).map(<[u8]>::to_vec).collect()
}

/// `files` in groups that each fit a command line.
fn groups(files: &[OsString]) -> Vec<&[OsString]> {
    let mut groups = Vec::new();
    let (mut from, mut bytes) = (0, 0);
    for (at, file) in files.iter().enumerate() {
        bytes += file.len();
        if at - from + 1 == PATHS || bytes >= PATHS_BYTES {
            groups.push(&files[from..=at]);
            (from, bytes) = (at + 1, 0);
        }
    }
    groups.push(&files[from..]);
    groups.retain(|group| !group.is_empty());
    groups
}

impl Scratch {
    /// A scratch in the new folder `dir`, for the repository of the worktree at `at`.
    pub fn new(dir: PathBuf, at: &Path) -> io::Result<Self> {
        let repo = Repo::of(at)?;
        let store = Store {
            dir: dir.join("git"),
        };
        let scratch = Self { dir, store, repo };
        scratch.store.create(&scratch.repo)?;
        // A shallow clone's history ends at the commits this names.
        let shallow = scratch.repo.common.join("shallow");
        if shallow.exists() {
            std::fs::copy(shallow, scratch.store.bare().join("shallow"))?;
        }
        Ok(scratch)
    }

    /// `git <args>` in Hive's own repository, whose configuration is its alone; `index` is its
    /// index, when it needs one.
    fn own(&self, index: Option<&Path>, args: &[&str], input: &[u8]) -> io::Result<Vec<u8>> {
        let mut command = self.store.command(&self.store.dir)?;
        command
            .arg("--git-dir")
            .arg(self.store.bare())
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1");
        // The same whoever and whenever: the ids tell whether anything changed.
        for who in ["AUTHOR", "COMMITTER"] {
            command
                .env(format!("GIT_{who}_NAME"), "Hive")
                .env(format!("GIT_{who}_EMAIL"), "hive@localhost")
                .env(format!("GIT_{who}_DATE"), "1000000000 +0000");
        }
        if let Some(index) = index {
            command.env("GIT_INDEX_FILE", index);
        }
        said(command, &words(args), input)
    }

    /// Git in the worktree at `at` through `index`, new objects going to Hive's repository and
    /// the repository's filters turned off.
    fn there(&self, at: &Path, index: &Path) -> io::Result<Command> {
        let mut command = self.store.command(at)?;
        command
            .args(git::filters(at)?)
            .env("GIT_INDEX_FILE", index)
            .env("GIT_OBJECT_DIRECTORY", self.store.bare().join("objects"));
        Ok(command)
    }

    /// Writes what the worktree at `at` holds now into Hive's repository.
    pub fn save(&self, at: &Path) -> io::Result<Saved> {
        self.repo.settled(at)?;
        for (name, why) in [
            (
                "BISECT_LOG",
                "A bisect is in progress in this worktree: finish it first",
            ),
            (
                "locked",
                "This worktree is locked: `git worktree unlock` it first",
            ),
        ] {
            // Beside the worktree's own index.
            if self.repo.index.with_file_name(name).exists() {
                return Err(io::Error::other(why));
            }
        }
        let head = worktree::commit_of(at, "HEAD").filter(|head| object_id(head));
        let head = head.ok_or_else(|| io::Error::other("This worktree has no commit yet"))?;
        let on = git::output(at, &["symbolic-ref", "--quiet", "HEAD"], &[0, 1])?;
        let on = String::from_utf8_lossy(on.trim_ascii()).into_owned();
        let branch = on.strip_prefix("refs/heads/").map(str::to_owned);

        // A copy, as old as the user's: git goes by its age.
        let index = self.dir.join("staged.index");
        if self.repo.index.exists() {
            seed(&self.repo.index, &index)?;
        }
        let staged = said(self.there(at, &index)?, &words(&["write-tree"]), &[])?;
        let staged = id(&staged)?;
        let whole = (self.store).snapshot(at, &self.repo, &self.store.index(ID))?;
        let changed: HashSet<Vec<u8>> = [&whole, &staged]
            .into_iter()
            .map(|tree| self.differ(&head, tree, "--name-only"))
            .collect::<io::Result<Vec<_>>>()?
            .iter()
            .flat_map(|out| set(out))
            .collect();
        let tree = self.exact(at, &index, &whole)?;
        let modes = self.modes(at, &staged, &tree)?;

        let commit = |tree: &str, parents: &[&str]| {
            let mut args = vec!["commit-tree", "-m", "Hive: an archived worktree"];
            args.extend(parents.iter().flat_map(|parent| ["-p", *parent]));
            args.push(tree);
            id(&self.own(None, &args, &[])?)
        };
        let staged = commit(&staged, &[&head])?;
        let modes = commit(&modes, &[])?;
        Ok(Saved {
            files: commit(&tree, &[&head, &staged, &modes])?,
            staged,
            head,
            branch,
            changed: changed.len() as u64,
            whole,
        })
    }

    /// What differs between two trees, told as `how` says.
    fn differ(&self, from: &str, to: &str, how: &str) -> io::Result<Vec<u8>> {
        self.own(
            None,
            &["diff-tree", "-r", "-z", "--no-renames", how, from, to],
            &[],
        )
    }

    /// `whole` with the exact bytes of the files that git would not check out as they are.
    fn exact(&self, at: &Path, index: &Path, whole: &str) -> io::Result<String> {
        let (mut files, mut lines) = (Vec::new(), Vec::new());
        let line = |mode: &str, blob: &str, name: &[u8]| {
            [format!("{mode} {blob}\t").as_bytes(), name, b"\0"].concat()
        };
        for name in self.inexact(at, index, whole)? {
            let path = at.join(git::os_string(&name));
            match path.symlink_metadata() {
                // Hidden from git, and not there: it comes back as git has it.
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Ok(meta) if meta.is_symlink() => {
                    let target = std::fs::read_link(&path)?.into_os_string();
                    let write = ["hash-object", "-w", "--stdin"];
                    let blob = id(&self.own(None, &write, target.as_encoded_bytes())?)?;
                    lines.extend(line("120000", &blob, &name));
                }
                meta => files.push((name, crate::mode::executable(&meta?))),
            }
        }
        let paths: Vec<OsString> = files.iter().map(|(name, _)| git::os_string(name)).collect();
        let mut blobs = Vec::new();
        for group in groups(&paths) {
            let mut args = words(&["hash-object", "-w", "--no-filters", "--"]);
            args.extend(group.iter().map(OsString::as_os_str));
            let out = said(self.there(at, index)?, &args, &[])?;
            blobs.extend(String::from_utf8_lossy(&out).lines().map(str::to_owned));
        }
        for ((name, executable), blob) in files.iter().zip(&blobs) {
            let mode = if *executable { "100755" } else { "100644" };
            lines.extend(line(mode, blob, name));
        }
        if lines.is_empty() {
            return Ok(whole.to_owned());
        }
        let index = self.dir.join("files.index");
        self.own(Some(&index), &["read-tree", whole], &[])?;
        self.own(
            Some(&index),
            &["update-index", "-z", "--index-info"],
            &lines,
        )?;
        id(&self.own(Some(&index), &["write-tree"], &[])?)
    }

    /// The files of `whole` whose bytes on the disk git would not check out: all that are not
    /// their blob, but those a filter driver of the user's makes (Git LFS) and git, looking at
    /// their dates through `index`, has as they were checked out.
    fn inexact(&self, at: &Path, index: &Path, whole: &str) -> io::Result<Vec<Vec<u8>>> {
        let mut inexact = self.store.inexact(at, ID, whole)?;
        let list = |args: &[&str], input: &[u8]| said(self.there(at, index)?, &words(args), input);
        let asked = inexact.join(&0);
        let attributes = list(&["check-attr", "-z", "--stdin", "filter"], &asked)?;
        let attributes: Vec<&[u8]> = attributes.split(|&b| b == 0).collect();
        let driven = (attributes.as_chunks::<3>().0.iter())
            .filter(|[_, _, driver]| !matches!(*driver, b"unspecified" | b"unset" | b"set"))
            .map(|[name, ..]| name.to_vec());
        let mut driven: HashSet<Vec<u8>> = driven.collect();
        let raw = ["diff-files", "--name-only", "-z", "--ignore-submodules=all"];
        for name in names(&list(&raw, &[])?) {
            driven.remove(name);
        }
        // `H path`: an `S`, or a small letter, is one git was told not to look at.
        for told in names(&list(&["ls-files", "-v", "-z"], &[])?) {
            if told[0] != b'H' {
                driven.remove(told.get(2..).unwrap_or_default());
            }
        }
        inexact.retain(|name| !driven.contains(name));
        Ok(inexact)
    }

    /// A tree with one blob, `modes`: the permissions of the files of `tree` that `staged` has
    /// not, or has otherwise, when they are none git gives: `600 <path>`, each ended by a NUL.
    fn modes(&self, at: &Path, staged: &str, tree: &str) -> io::Result<String> {
        let mut told = Vec::new();
        for name in names(&self.differ(staged, tree, "--name-only")?) {
            // One deleted has none.
            let Ok(meta) = at.join(git::os_string(name)).symlink_metadata() else {
                continue;
            };
            let mode = crate::mode::of(&meta) & 0o777;
            if meta.is_file() && !matches!(mode, 0o644 | 0o755) {
                told.extend([format!("{mode:o} ").as_bytes(), name, b"\0"].concat());
            }
        }
        let blob = id(&self.own(None, &["hash-object", "-w", "--stdin"], &told)?)?;
        let entry = format!("100644 blob {blob}\tmodes\n");
        id(&self.own(None, &["mktree"], entry.as_bytes())?)
    }

    /// What archiving the worktree at `at`, of the project at `root`, keeps and does not, and what
    /// it is saved as.
    pub fn look(&self, root: &Path, at: &Path) -> io::Result<(Look, Saved)> {
        if let Some(inside) =
            (worktree::list(root)?.into_iter()).find(|wt| wt.path != at && wt.path.starts_with(at))
        {
            return Err(io::Error::other(format!(
                "It holds the worktree {}: archive or delete that one first",
                inside.path.display()
            )));
        }
        let saved = self.save(at)?;
        let mut lost = Vec::new();
        for entry in names(&self.own(None, &["ls-tree", "-r", "-z", &saved.whole], &[])?) {
            let Some(name) = entry.strip_prefix(b"160000 commit ") else {
                continue;
            };
            let name = name.splitn(2, |&b| b == b'\t').nth(1).unwrap_or_default();
            // A submodule not checked out has nothing of its own.
            if at.join(git::os_string(name)).join(".git").exists() {
                lost.push(kept(name, NESTED));
            }
        }
        for name in self.store.unseen(at, &self.store.index(ID), &saved.whole)? {
            if name.is_empty() {
                return Err(io::Error::other(ELSEWHERE));
            }
            let folder = at.join(git::os_string(&name));
            let why = if set_aside(&name) {
                ASIDE
            } else if folder.is_dir() && std::fs::read_dir(&folder).is_err() {
                UNREAD
            } else {
                IGNORED
            };
            lost.push(kept(&name, why));
        }
        let sparse = ["config", "--type=bool", "--get", "core.sparseCheckout"];
        let sparse = git::output(at, &sparse, &[0, 1])? == b"true\n";
        let notes = Vec::from_iter(sparse.then(|| SPARSE.to_owned()));
        let mut token = DefaultHasher::new();
        (&notes, lost.len()).hash(&mut token);
        for KeptFile { path, why } in &lost {
            (path, why).hash(&mut token);
        }
        let more = lost.len().saturating_sub(SHOWN) as u64;
        lost.truncate(SHOWN);
        let look = Look {
            changed: saved.changed,
            branch: saved.branch.clone(),
            not_kept: lost,
            more,
            notes,
            token: format!("{:016x}", token.finish()),
        };
        Ok((look, saved))
    }

    /// Whether `saved` holds all of what the worktree is `now`: it is the same, or only has fewer
    /// files (the archive script cleaned up).
    pub fn holds(&self, saved: &Saved, now: &Saved) -> io::Result<bool> {
        let same = |of: &Saved| (of.head.clone(), of.branch.clone(), of.staged.clone());
        if same(saved) != same(now) {
            return Ok(false);
        }
        let told = self.differ(&saved.files, &now.files, "--name-status")?;
        // A status, then its file.
        Ok(names(&told).step_by(2).all(|status| status == b"D"))
    }

    /// The commits the project at `root` keeps whatever becomes of `branch`: its main branch's
    /// and its remotes' default one's.
    fn bases(&self, root: &Path, branch: Option<&str>) -> io::Result<Vec<String>> {
        let refs = [
            "for-each-ref",
            "--format=%(objectname) %(refname)",
            "refs/heads/main",
            "refs/heads/master",
            "refs/heads/trunk",
            "refs/remotes/*/HEAD",
        ];
        let out = git::output(root, &refs, &[0])?;
        let own = branch.map(|branch| format!("refs/heads/{branch}"));
        let base = |line: &str| {
            let (id, name) = line.split_once(' ')?;
            (own.as_deref() != Some(name) && object_id(id)).then(|| format!("^{id}"))
        };
        Ok(String::from_utf8_lossy(&out)
            .lines()
            .filter_map(base)
            .collect())
    }

    /// Writes `saved` to the new file `to`, with every commit the project at `root` may lose.
    pub fn bundle(&self, root: &Path, saved: &Saved, to: &Path) -> io::Result<()> {
        for (name, commit) in [(FILES, &saved.files), (STAGED, &saved.staged)] {
            self.own(None, &["update-ref", name, commit], &[])?;
        }
        let bases = self.bases(root, saved.branch.as_deref())?;
        let to = to.to_str();
        let to = to.ok_or_else(|| io::Error::other("Hive's folder has a name that is not text"))?;
        let mut args = vec!["bundle", "create", "--quiet", to, FILES, STAGED];
        args.extend(bases.iter().map(String::as_str));
        self.own(None, &args, &[]).map(drop)
    }

    /// Fails unless the project has the commits `bundle` builds on.
    pub fn readable(&self, bundle: &Path) -> io::Result<()> {
        self.bundled(&["bundle", "verify"], bundle).map(drop)
    }

    fn bundled(&self, args: &[&str], bundle: &Path) -> io::Result<Vec<u8>> {
        let bundle = bundle.to_string_lossy();
        let args = [args, &[&*bundle]].concat();
        self.own(None, &args, &[])
            .map_err(|err| match err.to_string().contains("prerequisite") {
                true => io::Error::other(format!("{GONE}: {err}")),
                false => err,
            })
    }

    /// Reads `bundle` whole into Hive's repository: every object of the commits `files` and
    /// `staged` is there and is what its id says, or the project at `root` has it.
    pub fn load(
        &self,
        root: &Path,
        bundle: &Path,
        (files, staged): (&str, &str),
    ) -> io::Result<()> {
        self.bundled(&["bundle", "unbundle"], bundle)?;
        for (name, commit) in [(FILES, files), (STAGED, staged)] {
            self.own(None, &["update-ref", name, commit], &[])?;
        }
        let bases = self.bases(root, None)?;
        let mut args = vec!["rev-list", "--verify-objects", "--quiet", FILES, STAGED];
        args.extend(bases.iter().map(String::as_str));
        self.own(None, &args, &[]).map(drop)
    }

    /// Gives the repository at `root` the commit a loaded archive was on and what was staged,
    /// which its index is about to name. No ref of it is made or moved.
    pub fn give(&self, root: &Path) -> io::Result<()> {
        let from = self.store.bare().into_os_string();
        let mut args = words(&["-c", "protocol.file.allow=always"]);
        args.extend(words(&[
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-write-fetch-head",
        ]));
        args.extend(words(&[
            "--no-recurse-submodules",
            "--no-auto-maintenance",
            "--no-prune",
        ]));
        args.extend([OsStr::new("--"), &from, OsStr::new(STAGED)]);
        said(git::command(root)?, &args, &[]).map(drop)
    }

    /// Makes the new worktree at `at`, checked out at `head`, what a loaded archive has: what was
    /// staged, then the exact bytes of every file that is not as its index says.
    pub fn fill(&self, at: &Path, (head, files, staged): (&str, &str, &str)) -> io::Result<()> {
        if !self.differ(head, staged, "--name-only")?.is_empty() {
            // The user's git, with the repository's filters, as `git worktree add`'s checkout.
            let read = words(&["read-tree", "--reset", "-u", staged]);
            said(git::command(at)?, &read, &[])?;
        }
        let told = self.differ(staged, files, "--name-status")?;
        let told: Vec<&[u8]> = names(&told).collect();
        let mut write = Vec::new();
        // The deleted ones first: a file may be where one of their folders was.
        for [status, name] in told.as_chunks::<2>().0 {
            match *status {
                b"D" => drop_file(at, Path::new(&git::os_string(name)))?,
                _ => write.extend([*name, b"\0"].concat()),
            }
        }
        if !write.is_empty() {
            let raw = |args: &[&str], input: &[u8]| {
                said(self.store.as_hives(at, ID, files)?, &words(args), input)
            };
            raw(&["read-tree", files], &[])?;
            raw(&["checkout-index", "--force", "-z", "--stdin"], &write)?;
        }
        let modes = format!("{files}^3:modes");
        for told in names(&self.own(None, &["cat-file", "blob", &modes], &[])?) {
            let (mode, name) = told.split_at(told.iter().position(|&b| b == b' ').unwrap_or(0));
            let mode = u32::from_str_radix(&String::from_utf8_lossy(mode), 8);
            let mode = mode.map_err(io::Error::other)? & 0o777;
            let name = git::os_string(name.get(1..).unwrap_or_default());
            // Through no link, whatever the checkout's hooks made.
            let file = crate::file::PlainFiles::new(&crate::paths::canonical(at)?)?
                .open(Path::new(&name))?;
            crate::mode::set(&file, mode)?;
        }
        Ok(())
    }
}

/// Deletes the file `name` of the new worktree at `at`, and the folders this leaves empty, never
/// through a link; one that is not there already is as wanted.
fn drop_file(at: &Path, name: &Path) -> io::Result<()> {
    let linked = |folder: &Path| at.join(folder).is_symlink();
    if name.ancestors().skip(1).any(linked) {
        return Ok(());
    }
    match std::fs::remove_file(at.join(name)) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        removed => removed?,
    }
    let over = name
        .ancestors()
        .skip(1)
        .filter(|over| *over != Path::new(""));
    for folder in over {
        // One that still holds something stays, and so do those over it.
        if std::fs::remove_dir(at.join(folder)).is_err() {
            break;
        }
    }
    Ok(())
}

fn kept(name: &[u8], why: &str) -> KeptFile {
    KeptFile {
        path: crate::adapter::clip(&String::from_utf8_lossy(name), 1000),
        why: why.to_owned(),
    }
}

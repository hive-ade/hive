//! What an archive holds of a worktree ([`super`]), written and read with git, in a repository of
//! Hive's own ([`Scratch`]) that finds the project's objects as its alternate.
//!
//! Three commits, on the one the worktree was on (`git stash`'s way):
//!
//! - **staged:** the index as a tree;
//! - **files:** the worktree's files, tracked or not, but those git ignores. The blob of a file
//!   whose bytes git would change on their way in or out is those bytes, whatever changes them
//!   (line endings, `$Id$`, a filter: Git LFS, nbstripout), also when git was told not to look;
//! - **modes:** the permissions of the files, when git keeps no such.
//!
//! No filter, hook or program of the repository runs here, neither to save nor to bring back.

use std::collections::{BTreeMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::left_out::{self, Lost, Tree, Walk};
use super::{Look, TIME};
use crate::disk_use::Bounds;
use crate::git::{self, Stdout};
use crate::snapshot::{Repo, Store, object_id, seed};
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

const SPARSE: &str =
    "Its sparse checkout is not kept: it comes back with every file, as git stores it.";
const SETTINGS: &str = "Its own settings (git config --worktree) are not kept.";
const GONE: &str = "The project no longer has the commits this archive builds on";
/// What to do about a file of this worktree's own version; its history has no such way.
const DOWNLOAD: &str = "download it first: `git sparse-checkout disable` in this worktree does";
const OLDER: &str = "Git never downloaded some older files of this branch (a partial clone), so \
                     an archive could not hold its commits";
const UNREADABLE: &str = "Hive could not read the archive whole";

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
pub(super) fn id(out: &[u8]) -> io::Result<String> {
    let id = String::from_utf8_lossy(out.trim_ascii()).into_owned();
    let is = object_id(&id).then_some(id);
    is.ok_or_else(|| io::Error::other("git named no object"))
}

/// The names of a `-z` listing.
pub(super) fn names(out: &[u8]) -> impl Iterator<Item = &[u8]> {
    out.split(|&b| b == 0).filter(|name| !name.is_empty())
}

fn set(out: &[u8]) -> HashSet<Vec<u8>> {
    names(out).map(<[u8]>::to_vec).collect()
}

/// `files` in groups that each fit a command line.
pub(super) fn groups(files: &[OsString]) -> Vec<&[OsString]> {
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
            .env("GIT_CONFIG_NOSYSTEM", "1")
            // [`Scratch::bundled`] reads what it says.
            .env("LC_ALL", "C");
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
        // It goes on git's command line when the worktree comes back.
        let named = branch.as_deref().map(|on| worktree::check_branch(at, on));
        named.transpose().map_err(io::Error::other)?;

        // A copy, as old as the user's: git goes by its age.
        let index = self.dir.join("staged.index");
        if self.repo.index.exists() {
            seed(&self.repo.index, &index)?;
        }
        let staged = said(self.there(at, &index)?, &words(&["write-tree"]), &[])?;
        let staged = id(&staged)?;
        let whole = (self.store).snapshot(at, &self.repo, &self.store.index(ID))?;
        // Before any is looked for on the disk.
        self.names_checked(&[&head, &staged, &whole])?;
        let changed: HashSet<Vec<u8>> = [&whole, &staged]
            .into_iter()
            .map(|tree| self.differ(&head, tree, "--name-only"))
            .collect::<io::Result<Vec<_>>>()?
            .iter()
            .flat_map(|out| set(out))
            .collect();
        let tree = self.exact(at, &index, &whole)?;
        let modes = self.modes(at, &self.tree(&tree)?)?;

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

    /// Fails unless every file of the trees `ids` has a name one may have ([`plain`]).
    fn names_checked(&self, ids: &[&str]) -> io::Result<()> {
        for id in ids {
            let list = ["ls-tree", "-r", "-z", "--name-only", id];
            checked(names(&self.own(None, &list, &[])?))?;
        }
        Ok(())
    }

    /// The names of the tree `id`.
    pub fn tree(&self, id: &str) -> io::Result<Tree> {
        let listing = self.own(None, &["ls-tree", "-r", "-z", id], &[])?;
        Ok(Tree::parse(&listing))
    }

    /// What differs between two trees, told as `how` says.
    fn differ(&self, from: &str, to: &str, how: &str) -> io::Result<Vec<u8>> {
        self.own(
            None,
            &["diff-tree", "-r", "-z", "--no-renames", how, from, to],
            &[],
        )
    }

    /// `whole` with the exact bytes of the files whose blob is not that.
    fn exact(&self, at: &Path, index: &Path, whole: &str) -> io::Result<String> {
        let (mut files, mut lines) = (Vec::new(), Vec::new());
        let line = |mode: &str, blob: &str, name: &[u8]| {
            [format!("{mode} {blob}\t").as_bytes(), name, b"\0"].concat()
        };
        for name in self.store.inexact(at, ID, whole)? {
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
        let put = ["update-index", "-z", "--index-info"];
        self.own(Some(&index), &put, &lines)?;
        id(&self.own(Some(&index), &["write-tree"], &[])?)
    }

    /// A tree with one blob, `modes`: the permissions of the files of `tree` when they are none
    /// git gives: `600 <path>`, each ended by a NUL.
    fn modes(&self, at: &Path, tree: &Tree) -> io::Result<String> {
        let mut told = Vec::new();
        for name in &tree.files {
            // One hidden from git, and not there, has none.
            let Ok(meta) = at.join(git::os_string(name)).symlink_metadata() else {
                continue;
            };
            let mode = crate::mode::of(&meta) & 0o777;
            if meta.is_file() && !matches!(mode, 0o644 | 0o755) {
                told.extend([format!("{mode:o} ").as_bytes(), name.as_slice(), b"\0"].concat());
            }
        }
        let blob = id(&self.own(None, &["hash-object", "-w", "--stdin"], &told)?)?;
        let entry = format!("100644 blob {blob}\tmodes\n");
        id(&self.own(None, &["mktree"], entry.as_bytes())?)
    }

    /// What archiving the worktree at `at`, of the project at `root`, keeps and does not, what it
    /// is saved as, and all that is lost.
    pub fn look(&self, root: &Path, at: &Path) -> io::Result<(Look, Saved, Vec<Lost>)> {
        if let Some(inside) =
            (worktree::list(root)?.into_iter()).find(|wt| wt.path != at && wt.path.starts_with(at))
        {
            return Err(io::Error::other(format!(
                "It holds the worktree {}: archive or delete that one first",
                inside.path.display()
            )));
        }
        let saved = self.save(at)?;
        self.whole(&saved)?;
        let lost = self.lost(at, &saved)?;
        let notes = self.notes(at)?;
        let mut token = DefaultHasher::new();
        (&notes, &lost).hash(&mut token);
        let look = Look {
            changed: saved.changed,
            branch: saved.branch.clone(),
            not_kept: lost.iter().take(SHOWN).map(Lost::shown).collect(),
            more: lost.len().saturating_sub(SHOWN) as u64,
            notes,
            token: format!("{:016x}", token.finish()),
        };
        Ok((look, saved, lost))
    }

    /// Fails unless every file of `saved` is here: git downloads those of a partial clone when it
    /// needs them, which a sparse checkout never did, and nothing is downloaded here.
    fn whole(&self, saved: &Saved) -> io::Result<()> {
        let mut blobs = BTreeMap::new();
        for commit in [&saved.files, &saved.staged] {
            let listing = self.own(None, &["ls-tree", "-r", "-z", commit], &[])?;
            for entry in names(&listing) {
                let mut parts = entry.splitn(2, |&b| b == b'\t');
                let (what, name) = (parts.next(), parts.next().unwrap_or_default());
                // `<mode> <type> <id>`; a submodule's commit is never here.
                let id = what.and_then(|what| what.rsplit(|&b| b == b' ').next());
                let blob = id.filter(|_| !entry.starts_with(b"160000"));
                blobs.extend(blob.map(|id| (id.to_vec(), name.to_vec())));
            }
        }
        let ids: Vec<&[u8]> = blobs.keys().map(Vec::as_slice).collect();
        let ids = [ids.join(&b'\n'), b"\n".to_vec()].concat();
        let told = self.own(None, &["cat-file", "--batch-check"], &ids)?;
        let absent = told
            .split(|&b| b == b'\n')
            .find_map(|line| line.strip_suffix(b" missing"));
        let Some(name) = absent.and_then(|id| blobs.get(id)) else {
            return Ok(());
        };
        let name = crate::adapter::clip(&String::from_utf8_lossy(name), 1000);
        Err(io::Error::other(format!(
            "{name} was never downloaded (a partial clone), so an archive could not bring it \
             back: {DOWNLOAD}"
        )))
    }

    /// All the worktree at `at` has that `saved` has not, by name.
    pub fn lost(&self, at: &Path, saved: &Saved) -> io::Result<Vec<Lost>> {
        let mut walk = Walk::new(Bounds::default());
        let mut lost = self.tree(&saved.files)?.left_out(at, &mut walk)?;
        // What git keeps for it alone, beside its index, goes with it.
        let modules = self.repo.index.with_file_name("modules");
        lost.extend(left_out::modules(at, &modules, &lost, &mut walk)?);
        let refs = ["refs/worktree/", "refs/bisect/", "refs/rewritten/"];
        let refs = [&["for-each-ref", "--format=%(refname)"][..], &refs].concat();
        lost.extend(left_out::refs(&git::output(at, &refs, &[0])?));
        Ok(lost)
    }

    /// What else is not kept of the worktree at `at`, and is no file.
    fn notes(&self, at: &Path) -> io::Result<Vec<String>> {
        let sparse = ["config", "--type=bool", "--get", "core.sparseCheckout"];
        let sparse = git::output(at, &sparse, &[0, 1])? == b"true\n";
        let mut notes = Vec::from_iter(sparse.then(|| SPARSE.to_owned()));
        let own = self.repo.index.with_file_name("config.worktree");
        if own.exists() {
            let own = own.into_os_string();
            let list = ["config", "--name-only", "--list", "-z", "--file"];
            let list = [&words(&list)[..], &[&own]].concat();
            let named = said(git::command(at)?, &list, &[])?;
            // A sparse checkout's are told of above.
            let of_sparse =
                |name: &[u8]| name.starts_with(b"core.sparsecheckout") || name == b"index.sparse";
            let others = names(&named).any(|name| !of_sparse(name));
            notes.extend(others.then(|| SETTINGS.to_owned()));
        }
        Ok(notes)
    }

    /// Whether `saved` holds all the files of the worktree at `at`, which is `now`: it is the
    /// same, or only has fewer (the archive script cleaned up).
    pub fn holds(&self, at: &Path, saved: &Saved, now: &Saved) -> io::Result<bool> {
        let same = |of: &Saved| (of.head.clone(), of.branch.clone(), of.staged.clone());
        if same(saved) != same(now) {
            return Ok(false);
        }
        let told = self.differ(&saved.files, &now.files, "--name-status")?;
        let told: Vec<&[u8]> = names(&told).collect();
        // Not one git was told to ignore meanwhile.
        let gone = |name: &[u8]| at.join(git::os_string(name)).symlink_metadata().is_err();
        let mut told = told.as_chunks::<2>().0.iter();
        Ok(told.all(|[status, name]| *status == b"D" && gone(name)))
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

    /// Writes `saved` to the new file `to`, with every commit the project at `root` may lose. The
    /// others it builds on, the project must keep: they are answered.
    pub fn bundle(&self, root: &Path, saved: &Saved, to: &Path) -> io::Result<Vec<String>> {
        for (name, commit) in [(FILES, &saved.files), (STAGED, &saved.staged)] {
            self.own(None, &["update-ref", name, commit], &[])?;
        }
        let bases = self.bases(root, saved.branch.as_deref())?;
        let to = super::text(to)?;
        let mut args = vec!["bundle", "create", "--quiet", to, FILES, STAGED];
        args.extend(bases.iter().map(String::as_str));
        self.own(None, &args, &[]).map_err(|err| {
            let mut args = vec!["rev-list", "--objects", "--missing=print", FILES, STAGED];
            args.extend(bases.iter().map(String::as_str));
            let told = self.own(None, &args, &[]).unwrap_or_default();
            let older = told
                .split(|&b| b == b'\n')
                .any(|line| line.starts_with(b"?"));
            if older { io::Error::other(OLDER) } else { err }
        })?;
        Ok(bases)
    }

    /// Makes refs of Hive's own ([`held`]) in the repository at `root` on `bases`, which the
    /// archive `id` builds on: whatever becomes of its branches, git keeps those commits.
    pub fn hold(&self, root: &Path, id: u64, bases: &[String]) -> io::Result<()> {
        let line = |(n, base): (usize, &String)| {
            let base = base.trim_start_matches('^');
            format!("update {}{n} {base}\n", held(id))
        };
        let refs: String = bases.iter().enumerate().map(line).collect();
        // Never through a symbolic one: it would move what that names.
        let update = words(&["update-ref", "--no-deref", "--stdin"]);
        said(self.store.command(root)?, &update, refs.as_bytes()).map(drop)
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
                true => io::Error::other(GONE),
                false => unreadable(err),
            })
    }

    /// Reads `bundle` whole into Hive's repository: every object of the commits `files` and
    /// `staged` is there and is what its id says, or the project at `root` has it. Every name in
    /// it is one of a file in a worktree: what is written, deleted or changed by name afterwards
    /// is inside.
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
        self.own(None, &args, &[]).map_err(unreadable)?;
        self.names_checked(&[&format!("{files}^1"), staged, files])?;
        let modes = self.permissions(files)?;
        checked(modes.iter().map(|(_, name)| name.as_slice()))
    }

    /// The files of the commit `files` with permissions git keeps no trace of ([`Scratch::modes`]).
    fn permissions(&self, files: &str) -> io::Result<Vec<(u32, Vec<u8>)>> {
        let modes = format!("{files}^3:modes");
        let read = |told: &[u8]| {
            let (mode, name) = told.split_at(told.iter().position(|&b| b == b' ').unwrap_or(0));
            let mode = u32::from_str_radix(&String::from_utf8_lossy(mode), 8);
            let name = name.get(1..).unwrap_or_default().to_vec();
            Ok((mode.map_err(io::Error::other)? & 0o777, name))
        };
        names(&self.own(None, &["cat-file", "blob", &modes], &[])?)
            .map(read)
            .collect()
    }

    /// Gives the repository at `root` the commit a loaded archive was on and what was staged,
    /// which its index is about to name. No ref of it is made or moved, and nothing its
    /// configuration names runs: neither what would tell the refs of a repository it borrows
    /// objects from, nor another transport in the place of this one (`url.<base>.insteadOf`).
    pub fn give(&self, root: &Path) -> io::Result<()> {
        let from = self.store.bare().into_os_string();
        let mut args = words(&["-c", "core.alternateRefsCommand=true"]);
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
        let mut command = self.store.command(root)?;
        command.env("GIT_ALLOW_PROTOCOL", "file");
        said(command, &args, &[]).map(drop)
    }

    /// Fills the new worktree at `at`, where nothing is checked out, with what a loaded archive
    /// has: its index is what was staged, and its files are their exact bytes.
    pub fn fill(&self, at: &Path, (files, staged): (&str, &str)) -> io::Result<()> {
        // Through no link.
        let mut files_at = crate::file::PlainFiles::new(&crate::paths::canonical(at)?)?;
        // `.worktreeinclude` brings the project's own files, also where the worktree had deleted
        // one it tracked.
        for from in [staged, &format!("{files}^1")] {
            let gone = ["diff-tree", "-r", "-z", "--no-renames", "--name-only"];
            let gone = [&gone[..], &["--diff-filter=D", from, files]].concat();
            for name in names(&self.own(None, &gone, &[])?) {
                files_at.remove(Path::new(&git::os_string(name)))?;
            }
        }
        said(self.store.command(at)?, &words(&["read-tree", staged]), &[])?;
        let raw = |args: &[&str]| said(self.store.as_hives(at, ID, files)?, &words(args), &[]);
        raw(&["read-tree", files])?;
        raw(&["checkout-index", "--force", "--all"])?;
        for (mode, name) in self.permissions(files)? {
            let file = files_at.open(Path::new(&git::os_string(&name)))?;
            crate::mode::set(&file, mode)?;
        }
        // Git learns which files are as its index says, for its next status not to read them all.
        // One a filter changes it takes for changed, until the user's git looks.
        let mut command = self.store.command(at)?;
        command.args(git::filters(at)?);
        let refresh = words(&["update-index", "-q", "--refresh"]);
        command.args(&refresh);
        let keep = Stdout::Max(LISTING);
        git::limited(command, "git", &refresh, &[], &[0, 1], keep, TIME).map(drop)
    }
}

/// Whether a file of a worktree may be named `name`: a path inside it, in none of whose folders
/// `.git` is, however the disk takes that name (macOS leaves out the characters git's own
/// `protectHFS` does). Git checks out no other, but a commit can be made with any.
pub(super) fn plain(name: &[u8]) -> bool {
    let ignored = |c: &char| {
        matches!(*c, '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{206a}'..='\u{206f}' | '\u{feff}')
    };
    name.split(|&b| b == b'/').all(|part| {
        let read = String::from_utf8_lossy(part);
        let read: String = read.chars().filter(|c| !ignored(c)).collect();
        !matches!(part, b"" | b"." | b"..") && !read.eq_ignore_ascii_case(".git")
    })
}

/// Fails unless each of `all` is a [`plain`] name.
fn checked<'a>(mut all: impl Iterator<Item = &'a [u8]>) -> io::Result<()> {
    let Some(name) = all.find(|name| !plain(name)) else {
        return Ok(());
    };
    let name = crate::adapter::clip(&String::from_utf8_lossy(name), 1000);
    Err(io::Error::other(format!(
        "{name:?} is no name a file of a worktree may have, and a commit of this one has it"
    )))
}

/// Where the refs of [`Scratch::hold`] for the archive `id` are.
pub(super) fn held(id: u64) -> String {
    format!("refs/hive/archives/{id}/")
}

/// Removes the refs [`Scratch::hold`] made in the repository at `root`, if it is still there.
pub(super) fn release(root: &Path, id: u64) -> io::Result<()> {
    let list = ["for-each-ref", "--format=delete %(refname)", &held(id)];
    let refs = git::output(root, &list, &[0])?;
    let mut command = git::command(root)?;
    // No program of the repository runs for that.
    command.args(["-c", "core.hooksPath=/dev/null"]);
    said(
        command,
        &words(&["update-ref", "--no-deref", "--stdin"]),
        &refs,
    )
    .map(drop)
}

fn unreadable(err: io::Error) -> io::Error {
    io::Error::new(err.kind(), format!("{UNREADABLE}: {err}"))
}

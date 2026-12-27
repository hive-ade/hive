//! What a turn proves of its files (37.13), which is all a restore may rely on:
//!
//! - **Exact:** the blob of a file in the turn's tree is the file's own bytes. A tree does not
//!   say so: git converts some files as it stores them (line endings, an encoding, `$Id$`, a
//!   filter that ran when the user staged them), and was told not to look at others. So every
//!   file is compared with its blob byte for byte. An index of its own (`<key>.exact`) remembers
//!   which were, by their stat data: only what changed is read again.
//! - **Absent:** nothing was at a path. All that was in the folder and not in the tree is listed
//!   after it, whatever the reason (ignored by any rule, a folder that could not be read), so a
//!   path neither in the tree nor in this list was not there.
//!
//! Git runs here as in Hive's own repository, never the worktree's: no configuration, attribute,
//! filter, hook or ignore rule of the worktree's applies.

use std::collections::{HashMap, HashSet};
use std::os::unix::fs::MetadataExt;

use super::*;

/// Most bytes of the listing of every file of a tree.
pub(super) const TREE_LIMIT: u64 = 64 << 20;
/// Why a file may not be deleted by a restore: [`Proof::absent`].
pub(super) const UNSEEN: &str = "Hive cannot tell that it was not there then";
/// Why a file may not be written by a restore: [`Proof::exact`].
pub(super) const INEXACT: &str = "Hive did not keep its exact bytes (git converts it or does \
                                  not look at it, or it changed as the turn started)";

/// What a turn noted; [`Proof::default`], of a turn that noted nothing, proves nothing.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Proof {
    known: bool,
    /// The files whose blob is not known to be their bytes, each with its stat data then: all
    /// that can tell whether one changed since.
    inexact: HashMap<Vec<u8>, String>,
    /// The files and folders that were there and not in the tree, in lower case (a file system
    /// may take two cases as one); an empty name: anything may have been.
    unseen: HashSet<String>,
}

impl Proof {
    /// Whether the blob of the file `name`, in the turn's tree, is its exact bytes.
    pub fn exact(&self, name: &[u8]) -> bool {
        self.known && !self.inexact.contains_key(name)
    }

    /// Whether the turn noted that the blob of the file `name` may not be its bytes.
    pub fn inexact(&self, name: &[u8]) -> bool {
        self.inexact.contains_key(name)
    }

    /// Whether `name`, not exact, may have changed since in the worktree at `dir`: its bytes
    /// then are not known, but untouched it is still as it was.
    pub fn touched(&self, dir: &Path, name: &[u8]) -> bool {
        (self.inexact.get(name)).is_some_and(|then| *then != stamp(dir, name))
    }

    /// Whether nothing was at `name`, which is not in the turn's tree, nor any of its folders
    /// other than as a folder of the tree's. `nested` are the repositories in the tree, whose
    /// files it does not tell, in lower case.
    pub fn absent(&self, name: &str, nested: &HashSet<String>) -> bool {
        let name = name.to_lowercase();
        let ends = name.match_indices('/').map(|(at, _)| at);
        let mut over = std::iter::once(0)
            .chain(ends)
            .chain([name.len()])
            .map(|end| &name[..end]);
        self.known && !over.any(|part| self.unseen.contains(part) || nested.contains(part))
    }

    /// As [`Store::prove`] writes it.
    fn parse(noted: &[u8]) -> Self {
        let mut proof = Self {
            known: true,
            ..Self::default()
        };
        for line in noted.split(|&b| b == 0) {
            match line.split_first() {
                Some((b'w', rest)) => {
                    let end = rest.iter().position(|&b| b == b' ').unwrap_or(rest.len());
                    let (stamp, name) = rest.split_at(end);
                    let stamp = String::from_utf8_lossy(stamp).into_owned();
                    (proof.inexact).insert(name.get(1..).unwrap_or_default().to_vec(), stamp);
                }
                Some((_, name)) => {
                    let name = String::from_utf8_lossy(name).to_lowercase();
                    proof.unseen.insert(name.trim_end_matches('/').to_owned());
                }
                None => {}
            }
        }
        proof
    }
}

/// The stat data of the file `name` in `dir`, which any change of it changes; empty when it is
/// not there.
fn stamp(dir: &Path, name: &[u8]) -> String {
    let there = dir.join(git::os_string(name)).symlink_metadata();
    there.map_or_else(
        |_| String::new(),
        |m| {
            let (ino, size) = (m.ino(), m.len());
            let (at, ns) = (m.mtime(), m.mtime_nsec());
            format!("{ino}.{size}.{at}.{ns}.{}.{}", m.ctime(), m.ctime_nsec())
        },
    )
}

impl Store {
    /// Notes what the turn whose tree is `tree`, just written from the worktree at `worktree` (id
    /// `id`), proves: the id of a blob.
    pub fn prove(&self, worktree: &Path, id: &str, tree: &str) -> io::Result<String> {
        let mut noted = Vec::new();
        for name in self.inexact(worktree, id, tree)? {
            // ponytail: one written between the two is taken as untouched since; it is still
            // never restored.
            noted.extend_from_slice(format!("w{} ", stamp(worktree, &name)).as_bytes());
            noted.extend_from_slice(&name);
            noted.push(0);
        }
        for name in self.unseen(worktree, id, tree)? {
            noted.push(b'd');
            noted.extend_from_slice(&name);
            noted.push(0);
        }
        let out = self.git(&args(&["hash-object", "-w", "--stdin"]), &noted)?;
        Ok(String::from_utf8_lossy(out.trim_ascii()).into_owned())
    }

    /// What the blob `noted` ([`Store::prove`]'s) proves; nothing without one.
    pub fn proof(&self, noted: Option<&str>) -> io::Result<Proof> {
        let Some(noted) = noted else {
            return Ok(Proof::default());
        };
        let out = self.plain(&["cat-file", "blob", noted], &[])?;
        Ok(Proof::parse(&out))
    }

    /// The files of `tree`, just written from the worktree at `worktree` (id `id`), whose blob is
    /// not what is in the folder, byte for byte.
    pub fn inexact(&self, worktree: &Path, id: &str, tree: &str) -> io::Result<Vec<Vec<u8>>> {
        let found = self.compared(worktree, id, tree);
        if found.is_err() {
            // The next one starts afresh.
            let index = self.exact(id);
            let _ = std::fs::remove_file(index.with_extension("exact.lock"));
            let _ = std::fs::remove_file(index);
        }
        found
    }

    fn compared(&self, worktree: &Path, id: &str, tree: &str) -> io::Result<Vec<Vec<u8>>> {
        let run = |git: &[&str], input: &[u8]| {
            let command = self.as_hives(worktree, id, tree)?;
            self.run_as(command, &args(git), input, (&[0], TREE_LIMIT))
        };
        // What was compared before and has not changed since stays known (`-m`), though the
        // files are others than the index's (`-i`).
        run(&["read-tree", "-i", "-m", tree], &[])?;
        let others = || {
            let raw = ["diff-files", "--raw", "-z", "--no-abbrev"];
            let raw = [&raw[..], &["--ignore-submodules=all"]].concat();
            let (raw, warned) = self.warned(self.as_hives(worktree, id, tree)?, &raw)?;
            Ok::<_, io::Error>((restore::entries(&raw), warned))
        };
        let (dirty, _) = others()?;
        let oid = |entry: &restore::Entry| entry.then.as_ref().map(|(_, oid)| oid.clone());
        let sizes = self.sizes(dirty.iter().filter_map(oid))?;
        // Another size tells without reading it: a Git LFS file is large, at every turn.
        let resized = dirty.into_iter().filter(|entry| {
            let size = oid(entry).and_then(|oid| sizes.get(&oid).copied());
            let there = worktree.join(git::os_string(&entry.name));
            there.symlink_metadata().ok().map(|meta| meta.len()) != size
        });
        let mut found: Vec<Vec<u8>> = resized.map(|entry| entry.name).collect();
        let input = found.join(&0);
        run(&["update-index", "--force-remove", "-z", "--stdin"], &input)?;
        run(&["update-index", "-q", "--refresh"], &[])?;
        let (others, warned) = others()?;
        found.extend(others.into_iter().map(|entry| entry.name));
        if warned {
            // It leaves out a file it could not look at (in a folder that cannot be read).
            let all = run(&["ls-files", "-z"], &[])?;
            let all = all.split(|&b| b == 0).filter(|name| !name.is_empty());
            let hidden = all.filter(|name| stamp(worktree, name).is_empty());
            found.extend(hidden.map(<[u8]>::to_vec));
        }
        Ok(found)
    }

    /// What `git`, given `args`, printed, and whether it warned of something.
    fn warned(&self, mut git: Command, options: &[&str]) -> io::Result<(Vec<u8>, bool)> {
        let args = args(options);
        git.args(&args);
        let keep = Stdout::Max(TREE_LIMIT);
        let ran = git::ran(git, "git", &args, &[], keep, TIME_LIMIT)?;
        let ran = git::checked(ran, "git", &args, &[0], keep)?;
        Ok((ran.out, !ran.err.is_empty()))
    }

    /// What is in the worktree at `worktree` (id `id`) and not in `tree`, just given to
    /// [`Store::inexact`]: a folder with nothing of the tree's as one; an empty name when git
    /// could not look everywhere.
    fn unseen(&self, worktree: &Path, id: &str, tree: &str) -> io::Result<Vec<Vec<u8>>> {
        let list = |options: &[&str]| {
            let others = ["ls-files", "--others", "-z", "--directory"];
            let git = self.as_hives(worktree, id, tree)?;
            self.warned(git, &[&others[..], options].concat())
        };
        let (mut found, warned) = list(&["--no-empty-directory"])?;
        if warned {
            // A folder it could not read: named too when it need not look into it.
            let (all, warned) = list(&[])?;
            found = all;
            if warned {
                return Ok(vec![Vec::new()]);
            }
        }
        let names = found.split(|&b| b == 0).filter(|name| !name.is_empty());
        Ok(names.map(<[u8]>::to_vec).collect())
    }

    /// The sizes of the blobs `oids`; one git no longer has is left out.
    pub fn sizes(&self, oids: impl Iterator<Item = String>) -> io::Result<HashMap<String, u64>> {
        let input: String = oids.map(|oid| format!("{oid}\n")).collect();
        let out = self.plain(&["cat-file", "--batch-check"], input.as_bytes())?;
        let out = String::from_utf8_lossy(&out);
        let size = |line: &str| {
            let (oid, rest) = line.split_once(" blob ")?;
            Some((oid.to_owned(), rest.parse().ok()?))
        };
        Ok(out.lines().filter_map(size).collect())
    }

    /// `git <args>` in the store with `input`, whose output may be as long as a tree's listing.
    pub fn plain(&self, git: &[&str], input: &[u8]) -> io::Result<Vec<u8>> {
        let mut command = self.command(&self.dir)?;
        command.arg("--git-dir").arg(self.bare());
        self.run_as(command, &args(git), input, (&[0], TREE_LIMIT))
    }

    /// The index of the worktree `id` whose files are known byte for byte.
    fn exact(&self, id: &str) -> PathBuf {
        self.index(id).with_extension("exact")
    }

    /// Git over the worktree at `worktree` (id `id`) as if it were the store's own, through
    /// [`Store::exact`], for ids as long as `tree`: it reads no configuration of the repository's, and its attributes come
    /// from the empty tree (`--attr-source`, git 2.41; an older git fails, and nothing is proven).
    fn as_hives(&self, worktree: &Path, id: &str, tree: &str) -> io::Result<Command> {
        let mut command = self.command(worktree)?;
        // As git names it in this repository's kind of ids.
        let empty = if tree.len() == 40 {
            "4b825dc642cb6eb9a060e54bf8d69288fbee4904"
        } else {
            "6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321"
        };
        command
            .args(["-c", "core.bare=false", "-c", "core.attributesFile="])
            .args(["-c", "core.fileMode=true", "-c", "core.symlinks=true"])
            .args(["-c", "core.trustctime=true", "-c", "core.checkStat=default"])
            .args(["-c", "core.autocrlf=false", "-c", "core.ignoreCase=false"])
            .args(["-c", "core.sparseCheckout=false"])
            .arg(format!("--attr-source={empty}"))
            .arg("--git-dir")
            .arg(self.bare())
            .arg("--work-tree")
            .arg(worktree)
            .env("GIT_ATTR_NOSYSTEM", "1")
            .env("GIT_INDEX_FILE", self.exact(id));
        Ok(command)
    }

    /// Drops the [`Store::exact`] of every worktree none of `turns` is of.
    pub fn drop_exact(&self, turns: &[Turn]) -> io::Result<()> {
        let kept: HashSet<PathBuf> = turns.iter().map(|t| self.exact(&t.worktree)).collect();
        for entry in std::fs::read_dir(&self.dir)?.filter_map(Result::ok) {
            let path = entry.path();
            if path.extension() == Some(OsStr::new("exact")) && !kept.contains(&path) {
                std::fs::remove_file(path)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;

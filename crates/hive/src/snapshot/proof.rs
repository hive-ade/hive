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
/// Why a file of a turn that noted nothing is neither written nor deleted.
pub(super) const UNKNOWN: &str = "Hive could not compare this turn's files when it started";
/// Why no turn can be restored with an older git.
const OLD_GIT: &str = "Restoring needs git 2.41 or later";
/// The most bytes read by one git call that compares files: one stopped by its time limit is
/// all that is read again at the next turn.
const BATCH: u64 = 1 << 30;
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
    /// The same as the folder spelled them, to ask it whether another spelling is one of them.
    names: Vec<String>,
}

/// `name`, a path, and every folder over it.
pub(super) fn over(name: &str) -> impl Iterator<Item = &str> {
    let ends = name.match_indices('/').map(|(at, _)| at);
    ends.chain([name.len()]).map(|end| &name[..end])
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

    /// Why the file `name`, which the turn has or not (`then`), is not proven.
    pub fn why(&self, then: bool) -> &'static str {
        match (self.known, then) {
            (false, _) => UNKNOWN,
            (_, true) => INEXACT,
            _ => UNSEEN,
        }
    }

    /// What was there and not in the tree, as the folder spelled it.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// Whether nothing was at `name`, which is not in the turn's tree, nor any of its folders
    /// other than as a folder of the tree's. `nested` are the repositories in the tree, whose
    /// files it does not tell, in lower case.
    pub fn absent(&self, name: &str, nested: &HashSet<String>) -> bool {
        let name = name.to_lowercase();
        let there = |part: &str| self.unseen.contains(part) || nested.contains(part);
        self.known && !there("") && !over(&name).any(there)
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
                    let name = String::from_utf8_lossy(name);
                    let name = name.trim_end_matches('/');
                    proof.unseen.insert(name.to_lowercase());
                    proof.names.push(name.to_owned());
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
    /// What `turn`, whose tree was just written from the worktree at `worktree`, proves, as
    /// [`Store::note`] keeps it; `unseen` was listed right after that tree ([`Store::unseen`]).
    pub fn prove(&self, worktree: &Path, turn: &Turn, unseen: Vec<Vec<u8>>) -> io::Result<Vec<u8>> {
        let (id, tree) = (&turn.worktree, &turn.tree);
        self.load(worktree, id, tree)?;
        let mut noted = Vec::new();
        for name in self.compared(worktree, id, tree, BATCH)? {
            // ponytail: one written between the two is taken as untouched since; it is still
            // never restored.
            noted.extend_from_slice(format!("w{} ", stamp(worktree, &name)).as_bytes());
            noted.extend_from_slice(&name);
            noted.push(0);
        }
        for name in unseen {
            noted.push(b'd');
            noted.extend_from_slice(&name);
            noted.push(0);
        }
        Ok(noted)
    }

    /// Keeps what `turn` proves, `noted`, in a blob with the turn: its id; none when the turn was
    /// dropped meanwhile.
    pub fn note(&self, turn: &Turn, noted: &[u8]) -> io::Result<Option<String>> {
        let mut record = self.read();
        let Some(kept) = record.turns.iter_mut().find(|t| t.is(turn)) else {
            return Ok(None);
        };
        let out = self.git(&args(&["hash-object", "-w", "--stdin"]), noted)?;
        let proof = Some(String::from_utf8_lossy(out.trim_ascii()).into_owned());
        kept.proof.clone_from(&proof);
        self.set_ref(kept)?;
        self.write(&record)?;
        Ok(proof)
    }

    /// What the blob `noted` ([`Store::prove`]'s) proves; nothing without one.
    pub(super) fn proof(&self, noted: Option<&str>) -> io::Result<Proof> {
        let Some(noted) = noted else {
            return Ok(Proof::default());
        };
        let out = self.plain(&["cat-file", "blob", noted], &[])?;
        Ok(Proof::parse(&out))
    }

    /// The files of `tree`, just written from the worktree at `worktree` (id `id`), whose blob is
    /// not what is in the folder, byte for byte.
    pub fn inexact(&self, worktree: &Path, id: &str, tree: &str) -> io::Result<Vec<Vec<u8>>> {
        self.load(worktree, id, tree)?;
        self.compared(worktree, id, tree, BATCH)
    }

    /// Reads `tree` into [`Store::exact`]: what was compared before and has not changed since
    /// stays known (`-m`), though the files are others than the index's (`-i`).
    fn load(&self, worktree: &Path, id: &str, tree: &str) -> io::Result<()> {
        let read = args(&["read-tree", "-i", "-m", tree]);
        let loaded = self.run(self.as_hives(worktree, id, tree)?, &read, &[]);
        loaded.map(drop).map_err(|err| {
            // The next one starts afresh.
            self.unlock(id);
            let _ = std::fs::remove_file(self.exact(id));
            plainly(err)
        })
    }

    /// Removes the lock that a git stopped in the middle left on [`Store::exact`].
    fn unlock(&self, id: &str) {
        let _ = std::fs::remove_file(self.exact(id).with_extension("exact.lock"));
    }

    /// [`Store::inexact`] of the `tree` just loaded, reading about `most` bytes at a time.
    fn compared(
        &self,
        worktree: &Path,
        id: &str,
        tree: &str,
        most: u64,
    ) -> io::Result<Vec<Vec<u8>>> {
        // What was compared until then stays known.
        (self.comparison(worktree, id, tree, most)).inspect_err(|_| self.unlock(id))
    }

    fn comparison(
        &self,
        worktree: &Path,
        id: &str,
        tree: &str,
        most: u64,
    ) -> io::Result<Vec<Vec<u8>>> {
        let run = |git: &[&str], input: &[u8]| {
            let command = self.as_hives(worktree, id, tree)?;
            self.run_as(command, &args(git), input, (&[0], TREE_LIMIT))
        };
        let others = || {
            let raw = ["diff-files", "--raw", "-z", "--no-abbrev"];
            let raw = [&raw[..], &["--ignore-submodules=all"]].concat();
            let (raw, warned) = self.warned(self.as_hives(worktree, id, tree)?, &raw)?;
            Ok::<_, io::Error>((restore::entries(&raw), warned))
        };
        let (dirty, _) = others()?;
        let oid = |entry: &restore::Entry| entry.then.as_ref().map(|(_, oid)| oid.clone());
        let sizes = self.sizes(dirty.iter().filter_map(oid))?;
        // All of them out of the index: they come back as they are compared.
        let names: Vec<&[u8]> = dirty.iter().map(|entry| entry.name.as_slice()).collect();
        let out = ["update-index", "--force-remove", "-z", "--stdin"];
        run(&out, &names.join(&0))?;
        let mut found = Vec::new();
        let mut unread = Vec::new();
        for entry in dirty {
            let there = worktree
                .join(git::os_string(&entry.name))
                .symlink_metadata();
            let size = there.ok().map(|meta| meta.len());
            match (entry.then, size) {
                (Some((mode, oid)), Some(size)) if sizes.get(&oid) == Some(&size) => {
                    let line = [format!("{mode} {oid}\t").as_bytes(), &entry.name, b"\0"].concat();
                    unread.push((line, size));
                }
                // Another size tells without reading it: a Git LFS file is large, at every turn.
                _ => found.push(entry.name),
            }
        }
        for batch in batches(unread, most) {
            run(&["update-index", "-z", "--index-info"], &batch)?;
            run(&["update-index", "-q", "--refresh"], &[])?;
        }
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

    /// What is in the worktree at `worktree` and not in `tree`, just written through `index`,
    /// spelled as the repository's git spells names (`core.precomposeUnicode`, macOS): a folder
    /// with nothing of the tree's as one; an empty name when git could not look everywhere.
    pub fn unseen(&self, worktree: &Path, index: &Path, tree: &str) -> io::Result<Vec<Vec<u8>>> {
        let key = "core.precomposeUnicode";
        let asked = ["config", "--type=bool", "--default=false", "--get", key];
        let spelled = self.run(self.command(worktree)?, &args(&asked), &[])?;
        let spelled = String::from_utf8_lossy(spelled.trim_ascii()).into_owned();
        let list = |options: &[&str]| {
            let others = ["ls-files", "--others", "-z", "--directory"];
            // An id is needed only for the index it replaces.
            let mut git = self.as_hives(worktree, "", tree)?;
            git.env("GIT_INDEX_FILE", index);
            git.arg("-c").arg(format!("{key}={spelled}"));
            // Any word of git's is taken as a warning, and this says nothing of the folder.
            git.args(["-c", "advice.sparseIndexExpanded=false"]);
            let listed = self.warned(git, &[&others[..], options].concat());
            listed.map_err(plainly)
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
    pub fn exact(&self, id: &str) -> PathBuf {
        self.index(id).with_extension("exact")
    }

    /// Git over the worktree at `worktree` (id `id`) as if it were the store's own, through
    /// [`Store::exact`], for ids as long as `tree`: it reads no configuration of the
    /// repository's, and its attributes come from the empty tree (`--attr-source`, git 2.41; an
    /// older git fails, and nothing is proven).
    pub fn as_hives(&self, worktree: &Path, id: &str, tree: &str) -> io::Result<Command> {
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

/// `err` of git, in plain words when it is too old for [`Store::as_hives`].
fn plainly(err: io::Error) -> io::Error {
    if err.to_string().contains("--attr-source") {
        return io::Error::other(OLD_GIT);
    }
    err
}

/// The lines of `files`, each with the bytes to read for it, together until they are `most`.
fn batches(files: Vec<(Vec<u8>, u64)>, most: u64) -> Vec<Vec<u8>> {
    let (mut batches, mut batch) = (Vec::new(), Vec::new());
    let mut left = most;
    for (line, size) in files {
        batch.extend(line);
        left = left.saturating_sub(size);
        if left == 0 {
            batches.push(std::mem::take(&mut batch));
            left = most;
        }
    }
    batches.extend((!batch.is_empty()).then_some(batch));
    batches
}

#[cfg(test)]
mod tests;

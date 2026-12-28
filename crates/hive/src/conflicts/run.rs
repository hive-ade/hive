//! The git calls of a run ([`super`]), and what they say.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use hive_protocol::{NotCompared, Worktree};

use super::diff::{Change, Diff, hashed, meet, sorted};
use super::{Base, Files, Large, Limits, Merge, Name, Pair, Read, Since, Tip, pair};
use crate::git::{self, Stdout, Watch};
use crate::procs::{self, Source};
use crate::snapshot::{Repo, Store, object_id, set_aside};

/// The longest a git call in the store may take, a merge included.
pub(super) const CALL: Duration = Duration::from_secs(10);
/// How often the memory of a git call is looked at ([`Limits::memory`]).
pub(super) const MEMORY_EVERY: Duration = Duration::from_millis(25);
/// The longest rule written for git ([`rule`]): it leaves out a line of attributes past 2048
/// bytes.
pub(super) const RULE: usize = 2000;
/// Uncommitted files looked at for a change their worktree's status does not tell (the same
/// counts, other content), and the most kept to be looked at.
pub(super) const LOOKED: usize = 2000;
/// Most bytes of a repository's index, copied to write a worktree's tree.
pub(super) const INDEX_LIMIT: u64 = 256 << 20;
/// Most bytes of a shallow clone's list of the commits its history ends at.
pub(super) const SHALLOW_LIMIT: u64 = 1 << 20;
/// The commits kept that two others share; past it they are asked again.
pub(super) const BASES: usize = 8192;
/// Files written this short a time before they were read may have changed while they were: a
/// file system's clock is coarser than the service's.
pub(super) const SLACK: Duration = Duration::from_millis(100);

/// A run's git calls on one repository's store: none once the run's time is over or the service
/// ends. What fails then is [`NotCompared::Waiting`].
pub(super) struct Run<'a> {
    pub(super) store: &'a Store,
    pub(super) limits: &'a Limits,
    pub(super) until: Instant,
    pub(super) stopped: &'a AtomicBool,
}

impl Run<'_> {
    pub(super) fn over(&self) -> bool {
        self.stopped.load(Ordering::SeqCst) || Instant::now() >= self.until
    }

    /// Why something failed now.
    pub(super) fn why(&self) -> NotCompared {
        if self.over() {
            NotCompared::Waiting
        } else {
            NotCompared::Failed
        }
    }

    /// What `command` with `args` said, exiting with one of `ok`, within [`CALL`], the run's time
    /// and [`Limits::memory`]: git may need more than what it was weighed to read.
    pub(super) fn said(
        &self,
        command: io::Result<Command>,
        args: &[&str],
        input: &[u8],
        ok: &[i32],
    ) -> Result<git::Ran, NotCompared> {
        if self.over() {
            return Err(NotCompared::Waiting);
        }
        let named: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        let time = CALL.min(self.until.saturating_duration_since(Instant::now()));
        let keep = Stdout::Cut(self.limits.output);
        let most = self.limits.memory;
        let mut large = false;
        let watch = Watch {
            every: MEMORY_EVERY,
            enough: &mut |pid, _| {
                let used = procs::memory(Source::System, pid);
                large = used.is_some_and(|used| most.checked_sub(used).is_none());
                large
            },
        };
        let ran = command.and_then(|mut command| {
            command.args(args);
            git::ran_watched(command, "git", &named, input, keep, time, watch)
        });
        let ran = ran.map_err(|_| self.why())?;
        match ran.code {
            _ if large => Err(NotCompared::Size),
            _ if ran.cut => Err(NotCompared::Many),
            Some(code) if ok.contains(&code) => Ok(ran),
            _ => Err(self.why()),
        }
    }

    /// `git` in the bare store. Its configuration is the store's alone, not even the user's: a
    /// merge driver is only a name in the attributes.
    pub(super) fn bare(&self) -> io::Result<Command> {
        let mut command = self.store.command(&self.store.dir)?;
        command
            .arg("--git-dir")
            .arg(self.store.bare())
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("GIT_CONFIG_COUNT")
            .env_remove("GIT_CONFIG_PARAMETERS")
            .env_remove("GIT_ATTR_SOURCE");
        Ok(command)
    }

    /// The output of `git <args>` in the bare store.
    pub(super) fn out(
        &self,
        args: &[&str],
        input: &[u8],
        ok: &[i32],
    ) -> Result<Vec<u8>, NotCompared> {
        self.said(self.bare(), args, input, ok).map(|ran| ran.out)
    }

    /// The files that differ between two commits, with their sizes; more than `most` are not
    /// compared.
    pub(super) fn diff(&self, from: &str, to: &str, most: usize) -> Result<Diff, NotCompared> {
        if from == to {
            return Ok(Diff::default());
        }
        let raw = ["diff-tree", "-r", "-z", "--raw", "--no-renames", from, to];
        let raw = self.out(&raw, &[], &[0])?;
        let listed = listed(&raw);
        if listed.len() > most {
            return Err(NotCompared::Many);
        }
        // Each object's size, in order; one that is missing fails the merge that needs it.
        let ids = listed.iter().flat_map(|file| [file.was, file.now]);
        let input: String = ids.flatten().map(|id| format!("{id}\n")).collect();
        let check = ["cat-file", "--batch-check=%(objectsize)"];
        let sizes = self.out(&check, input.as_bytes(), &[0])?;
        let sizes = String::from_utf8_lossy(&sizes);
        let mut sizes = sizes.lines().map(|line| line.parse().unwrap_or(0));
        // A file deleted and one added with the same content are a renamed one, one for one.
        let (mut gone, mut added) = (HashMap::new(), HashMap::new());
        for file in &listed {
            match (file.was, file.now) {
                (Some(id), None) => *gone.entry(id).or_insert(0) += 1,
                (None, Some(id)) => *added.entry(id).or_insert(0) += 1,
                _ => {}
            }
        }
        let paired = |left: &mut HashMap<&str, usize>, id: &str| {
            let left = left.get_mut(id).filter(|left| **left > 0);
            left.map(|left| *left -= 1).is_some()
        };
        let changes = listed.iter().map(|file| {
            let read = match (file.was, file.now) {
                (Some(id), None) => !paired(&mut added, id) && !file.link,
                (None, Some(id)) => !paired(&mut gone, id) && !file.link,
                _ => false,
            };
            let mut size = |id: Option<&str>| id.map(|_| sizes.next().unwrap_or(0));
            Change {
                path: file.path.to_vec(),
                was: size(file.was),
                now: size(file.now),
                read,
            }
        });
        Ok(Diff::of(changes.collect()))
    }

    /// Where `one` and `other` left each other, asked once.
    pub(super) fn base(
        &self,
        bases: &mut HashMap<Pair, Base>,
        one: &str,
        other: &str,
    ) -> Result<Base, NotCompared> {
        if one == other {
            return Ok(Base::One(one.to_owned()));
        }
        let asked = pair(one, other);
        if let Some(base) = bases.get(&asked) {
            return Ok(base.clone());
        }
        // It exits with 1 and says nothing when they share no commit.
        let out = self.out(&["merge-base", "--all", one, other], &[], &[0, 1])?;
        let out = text(&out);
        let base = match out.lines().collect::<Vec<_>>()[..] {
            [] => Base::Unrelated,
            [base] => Base::One(base.to_owned()),
            _ => Base::Several,
        };
        if bases.len() >= BASES {
            bases.clear();
        }
        bases.insert(asked, base.clone());
        Ok(base)
    }

    /// What `side` changed since it left the main branch, now at `main`; `None` for one that never
    /// did. `moved`: what the main branch changed since the commit it names, kept from one side to
    /// the next.
    pub(super) fn since(
        &self,
        bases: &mut HashMap<Pair, Base>,
        main: &Tip,
        side: &Tip,
        moved: &mut Option<(String, Arc<Diff>)>,
    ) -> Result<Option<Since>, NotCompared> {
        let base = match self.base(bases, &main.head, &side.head)? {
            Base::Unrelated => return Ok(None),
            Base::Several => return Err(NotCompared::History),
            Base::One(base) => base,
        };
        let most = self.limits.changed;
        let diff = self.diff(&base, &side.commit, most)?;
        let not_main = format!("^{}", main.head);
        let count = format!("--max-count={}", most.saturating_add(1));
        let own = if base == side.head {
            Vec::new()
        } else {
            self.out(&["rev-list", &count, &side.head, &not_main], &[], &[0])?
        };
        let own: Vec<u64> = text(&own).lines().map(|id| hashed(id.as_bytes())).collect();
        if own.len() > most {
            return Err(NotCompared::Many);
        }
        let known = moved.as_ref().filter(|(from, _)| *from == base);
        let brought = match known {
            Some((_, diff)) => diff.clone(),
            None => Arc::new(self.diff(&base, &main.commit, usize::MAX)?),
        };
        *moved = Some((base.clone(), brought.clone()));
        let weighed = self.weighed((&brought, &main.commit), (&diff, &side.commit));
        if weighed == Err(NotCompared::Waiting) {
            return Err(NotCompared::Waiting);
        }
        Ok(Some(Since {
            own: sorted(own),
            strayed: diff.strayed(&brought),
            main: weighed,
            base,
            diff: Arc::new(diff),
        }))
    }

    /// Whether merging two sides, by what each changed since one commit and its own commit, may
    /// be tried: `None` when they cannot conflict, else the files too large to be merged
    /// ([`Run::merge`]). What cannot be told by the sizes alone is left to [`Limits::memory`].
    pub(super) fn weighed(
        &self,
        (ours, one): (&Diff, &str),
        (theirs, other): (&Diff, &str),
    ) -> Result<Option<Large>, NotCompared> {
        if !ours.may_conflict(theirs) {
            return Ok(None);
        }
        let weighed = ours.weighed(theirs, self.limits.file, self.limits.merge);
        let weighed = weighed.ok_or(NotCompared::Size)?;
        // The attributes git reads: of the first one's, in the folders of the files it looks at,
        // those both changed and those added or deleted.
        let mut folders = HashSet::from([&b""[..]]);
        for change in ours.changes.iter().chain(&theirs.changes) {
            let path = &change.path[..];
            let sides = [ours, theirs].map(|side| side.change(path));
            if let [
                Some(Change {
                    was: Some(_),
                    now: Some(_),
                    ..
                }),
                None,
            ]
            | [
                None,
                Some(Change {
                    was: Some(_),
                    now: Some(_),
                    ..
                }),
            ] = sides
            {
                continue;
            }
            let ends = path.iter().enumerate().filter(|(_, b)| **b == b'/');
            folders.extend(ends.map(|(end, _)| &path[..=end]));
        }
        let attributes = folders.iter().map(|folder| {
            let folder = folder.to_vec();
            [one.as_bytes(), b":", &folder, b".gitattributes"].concat()
        });
        let sizes = self.sizes(attributes.collect())?;
        let attributes = sizes.into_iter().flatten().fold(0, u64::saturating_add);
        if attributes > self.limits.attributes {
            return Err(NotCompared::Size);
        }
        // A folder is renamed when nothing is left of it: what the other added there is merged
        // under another name, which no rule can name.
        if weighed.large_added || !weighed.large.is_empty() {
            let of = |commit: &str, folders: HashSet<&[u8]>| {
                let of = folders.into_iter();
                let of = of.map(|folder| [commit.as_bytes(), b":", folder].concat());
                of.collect::<Vec<_>>()
            };
            let mut asked = of(other, ours.added_in(theirs));
            asked.extend(of(one, theirs.added_in(ours)));
            if self.sizes(asked)?.contains(&None) {
                return Err(NotCompared::Size);
            }
        }
        // A name no rule can have.
        if weighed.large.iter().any(|(path, _)| rule(path).is_none()) {
            return Err(NotCompared::Size);
        }
        let large = weighed.large.into_iter();
        Ok(Some(
            large.map(|(path, sure)| (path.to_vec(), sure)).collect(),
        ))
    }

    /// The size of each of `objects`, in order; `None` for one that is not there.
    pub(super) fn sizes(&self, objects: Vec<Vec<u8>>) -> Result<Vec<Option<u64>>, NotCompared> {
        // One a line.
        if objects.iter().any(|name| name.contains(&b'\n')) {
            return Err(NotCompared::Size);
        }
        if objects.is_empty() {
            return Ok(Vec::new());
        }
        let input = objects.join(&b'\n');
        let check = ["cat-file", "--batch-check=%(objectsize)"];
        let sizes = self.out(&check, &input, &[0])?;
        let sizes = sizes.split(|&b| b == b'\n').take(objects.len());
        Ok(sizes.map(|size| text(size).parse().ok()).collect())
    }

    /// What merging two sides gives, the main branch when it has no `Since`.
    pub(super) fn pair(
        &self,
        bases: &mut HashMap<Pair, Base>,
        (one, ours): (&Tip, Option<&Since>),
        (other, theirs): (&Tip, &Since),
    ) -> Result<Merge, NotCompared> {
        let Some(ours) = ours else {
            // Only asked of one that may conflict.
            let large = theirs.main.clone()?.unwrap_or_default();
            let Some(files) = self.merge(&one.commit, &other.commit, &large)? else {
                return Ok(Merge::Clean);
            };
            let main = self.diff(&theirs.base, &one.commit, usize::MAX)?;
            let lacks = |path: &[u8]| [false, !theirs.diff.has(path, &main)];
            return Ok(self.found(files, &large, |_| Some(1), lacks));
        };
        // Commits of theirs they share, else the main branch's.
        let base = if meet(&ours.own, &theirs.own) {
            self.base(bases, &one.head, &other.head)?
        } else {
            self.base(bases, &ours.base, &theirs.base)?
        };
        let base = match base {
            Base::Unrelated => return Ok(Merge::Clean),
            Base::Several => return Err(NotCompared::History),
            Base::One(base) => base,
        };
        let new = |tip: &Tip, since: &Since| match since.base == base {
            true => Ok(since.diff.clone()),
            false => self.diff(&base, &tip.commit, usize::MAX).map(Arc::new),
        };
        let (first, second) = (new(one, ours)?, new(other, theirs)?);
        let (first, second) = ((&*first, &one.commit[..]), (&*second, &other.commit[..]));
        let Some((files, large)) = self.tried(first, second)? else {
            return Ok(Merge::Clean);
        };
        // What each conflicts on with the main branch as the other left it: the same versions of a
        // file the other did not touch are the main branch's. What it changed until then is weighed
        // from `base`, so only for two that share no commit of theirs.
        let brought = |by: &Since, place: usize| {
            let untouched = |file: &&Conflict| by.diff.change(&file.path).is_none();
            let mut asked: Vec<&Conflict> = files.iter().filter(untouched).collect();
            if asked.is_empty() {
                return Ok(Vec::new());
            }
            let main = self.diff(&base, &by.base, usize::MAX)?;
            // In the same order: git names the versions by it.
            let mut sides = [first, second];
            sides[place] = (&main, &by.base);
            let found = self.tried(sides[0], sides[1])?;
            let found = found.map_or(Vec::new(), |(files, _)| files);
            // Both in the order of their paths.
            asked.retain(|file| found.binary_search(file).is_ok());
            Ok(sorted(
                asked.iter().map(|file| hashed(&file.path)).collect(),
            ))
        };
        let brought: [Vec<u64>; 2] = if ours.apart(theirs) {
            [brought(theirs, 1)?, brought(ours, 0)?]
        } else {
            Default::default()
        };
        let alone = |path: &[u8]| {
            let path = hashed(path);
            brought
                .iter()
                .position(|files| files.binary_search(&path).is_ok())
        };
        let lacks = |path: &[u8]| [!first.0.has(path, second.0), !second.0.has(path, first.0)];
        Ok(self.found(files, &large, alone, lacks))
    }

    /// The files in conflict between two sides, and those too large to be merged
    /// ([`Run::weighed`], [`Run::merge`]); `None` for none.
    fn tried(
        &self,
        ours: (&Diff, &str),
        theirs: (&Diff, &str),
    ) -> Result<Option<(Vec<Conflict>, Large)>, NotCompared> {
        let Some(large) = self.weighed(ours, theirs)? else {
            return Ok(None);
        };
        let files = self.merge(ours.1, theirs.1, &large)?;
        Ok(files.map(|files| (files, large)))
    }

    /// `files`, those in conflict of a pair, those whose contents were not merged apart. `alone`:
    /// which of the pair is alone in one ([`Files::alone`]); `lacks`: [`Name::lacks`].
    fn found(
        &self,
        files: Vec<Conflict>,
        large: &Large,
        alone: impl Fn(&[u8]) -> Option<usize>,
        lacks: impl Fn(&[u8]) -> [bool; 2],
    ) -> Merge {
        let unsure = large.iter().filter(|(_, sure)| !sure);
        let unsure: HashSet<&[u8]> = unsure.map(|(path, _)| &path[..]).collect();
        let files = files.into_iter().map(|Conflict { path, .. }| {
            let (alone, lacks) = (alone(&path), lacks(&path));
            (Name { path, lacks }, alone)
        });
        let (large, sure) = files.partition(|(name, _)| unsure.contains(&name.path[..]));
        let most = self.limits.files;
        Merge::Found(Files::of(sure, most), Files::of(large, most))
    }

    /// The files in conflict when `other` is merged into `one`, by `git merge-tree --write-tree`'s
    /// exit status and output ([`merged`]); `None` for a clean merge. Git is told not to merge the
    /// contents of the files `large` names: it says that they are in conflict. The objects it
    /// writes go to [`merged_objects`].
    pub(super) fn merge(
        &self,
        one: &str,
        other: &str,
        large: &Large,
    ) -> Result<Option<Vec<Conflict>>, NotCompared> {
        // Over what the repository's own say. A conflict's markers are as long as an attribute
        // says, and in memory: never.
        let mut rules = b"* !conflict-marker-size\n".to_vec();
        for rule in large.iter().filter_map(|(path, _)| rule(path)) {
            rules.extend(rule);
        }
        let info = self.store.bare().join("info");
        let ruled = std::fs::create_dir_all(&info);
        let ruled = ruled.and_then(|()| std::fs::write(info.join("attributes"), rules));
        ruled.map_err(|_| NotCompared::Failed)?;
        let merge = [
            "merge-tree",
            "--write-tree",
            "--no-messages",
            "-z",
            one,
            other,
        ];
        let command = self.bare().map(|mut command| {
            // The commit whose `.gitattributes` it follows (git 2.41; an older one ignores it).
            command
                .env("GIT_ATTR_SOURCE", one)
                .env("GIT_OBJECT_DIRECTORY", merged_objects(self.store));
            command
        });
        let ran = self.said(command, &merge, &[], &[0, 1])?;
        merged(ran.code, &ran.out).ok_or(NotCompared::Failed)
    }

    /// The output of `git <args>` in the worktree at `dir`, with `options` before them.
    pub(super) fn at(
        &self,
        dir: &Path,
        (index, options): (Option<&Path>, &[OsString]),
        args: &[&str],
        input: &[u8],
        ok: &[i32],
    ) -> Result<Vec<u8>, NotCompared> {
        let command = self.store.command(dir).map(|mut command| {
            command.args(options);
            if let Some(index) = index {
                command
                    .env("GIT_INDEX_FILE", index)
                    .env("GIT_OBJECT_DIRECTORY", self.store.bare().join("objects"));
            }
            command
        });
        self.said(command, args, input, ok).map(|ran| ran.out)
    }

    /// The worktree `w` as a commit, and its uncommitted bytes in the store: `HEAD`'s, or, when it
    /// may be `dirty` and is, one on top of it in the store. `room`: the bytes left for it there.
    pub(super) fn read(
        &self,
        w: &Worktree,
        dirty: bool,
        room: u64,
    ) -> Result<(Read, u64), NotCompared> {
        let dir = Path::new(&w.path);
        // Without a commit yet it still says whether the repository is bare, then fails.
        let asked = ["rev-parse", "--is-bare-repository", "HEAD^{commit}"];
        let out = self.at(dir, (None, &[]), &asked, &[], &[0, 128])?;
        let out = text(&out);
        let mut lines = out.lines();
        let bare = lines.next().ok_or(NotCompared::Failed)? == "true";
        let Some(head) = lines.next().filter(|id| object_id(id)) else {
            return Ok((Read::Unborn, 0));
        };
        let mut tip = Tip {
            head: head.to_owned(),
            commit: head.to_owned(),
            dirty: Vec::new(),
            marks: marks(dir, &[], None),
        };
        let mut bytes = 0;
        if dirty && !bare {
            let index = self.store.index("");
            let written = self.written(dir, &index, &mut tip, room);
            let mut lock = index.clone().into_os_string();
            lock.push(".lock");
            // A git stopped half-way leaves the lock.
            let _ = std::fs::remove_file(lock);
            let _ = std::fs::remove_file(index);
            bytes = written?;
        }
        Ok((Read::Commit(Box::new(tip)), bytes))
    }

    /// Writes what the worktree at `dir` holds uncommitted into the store, as `tip`'s commit;
    /// its bytes there. Through `index`, a copy of the user's made each time: as fast as one kept,
    /// and only one is ever on disk. Nothing is written when it is more than `room`.
    pub(super) fn written(
        &self,
        dir: &Path,
        index: &Path,
        tip: &mut Tip,
        room: u64,
    ) -> Result<u64, NotCompared> {
        let since = SystemTime::now();
        let failed = |_| self.why();
        let repo = Repo::of(dir).map_err(failed)?;
        // No index yet (nothing ever staged): it starts empty.
        copied(&repo.index, index, INDEX_LIMIT).map_err(failed)?;
        let before = self.store.size();
        let filters = git::filters(dir).map_err(failed)?;
        let through = (Some(index), &filters[..]);
        // No git runs in a nested repository.
        let status = [
            "status",
            "--porcelain=v2",
            "-z",
            "--untracked-files=all",
            "--no-renames",
            "--ignore-submodules=dirty",
        ];
        let status = self.at(dir, through, &status, &[], &[0])?;
        let found = uncommitted(&status);
        if found.is_empty() {
            return Ok(0);
        }
        if found.len() > self.limits.changed {
            return Err(NotCompared::Many);
        }
        let sizes = found.iter().filter(|file| file.now == Now::Changed);
        let sizes = sizes.filter_map(|file| {
            let meta = std::fs::symlink_metadata(dir.join(git::os_string(file.path))).ok()?;
            (!meta.is_dir()).then_some(meta.len())
        });
        let bytes = sizes.fold(0, u64::saturating_add);
        if bytes > room {
            return Err(NotCompared::Size);
        }
        // The deleted ones first: one of them may be a folder of a new one, or the other way.
        let none = "0".repeat(tip.head.len());
        let (mut gone, mut changed) = (Vec::new(), Vec::new());
        for file in &found {
            match file.now {
                Now::Gone => {
                    gone.extend(format!("0 {none}\t").as_bytes());
                    gone.extend(file.path);
                    gone.push(0);
                }
                Now::Changed => {
                    changed.extend(file.path);
                    changed.push(0);
                }
                Now::Staged => {}
            }
        }
        let info = ["update-index", "-z", "--index-info"];
        self.at(dir, through, &info, &gone, &[0])?;
        let add = [
            "update-index",
            "-z",
            "--add",
            "--remove",
            "--replace",
            "--stdin",
        ];
        self.at(dir, through, &add, &changed, &[0])?;
        let tree = text(&self.at(dir, through, &["write-tree"], &[], &[0])?);
        tip.commit = self.commit(&tree, &tip.head)?;
        let looked = found.iter().take(LOOKED);
        tip.dirty = looked.map(|file| file.path.to_vec()).collect();
        tip.marks = marks(dir, &tip.dirty, Some(since));
        // The folders' listings too: those of a folder of many files are large.
        Ok(bytes.max(self.store.size().saturating_sub(before)))
    }

    /// A commit of `tree` on top of `head`, in the store: the same one for the same two, by
    /// nobody, and newer than any other, as git expects of a child.
    pub(super) fn commit(&self, tree: &str, head: &str) -> Result<String, NotCompared> {
        let by = "Hive <hive@localhost> 4102444800 +0000";
        let commit =
            format!("tree {tree}\nparent {head}\nauthor {by}\ncommitter {by}\n\nuncommitted\n");
        let args = ["hash-object", "-t", "commit", "-w", "--stdin"];
        let id = text(&self.out(&args, commit.as_bytes(), &[0])?);
        object_id(&id).then_some(id).ok_or(NotCompared::Failed)
    }

    /// The commit of the branch `trunk` of the repository at `dir`.
    pub(super) fn trunk(&self, dir: &Path, trunk: &str) -> Result<Read, NotCompared> {
        let name = format!("refs/heads/{trunk}^{{commit}}");
        let args = [
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &name,
        ];
        let head = text(&self.at(dir, (None, &[]), &args, &[], &[0])?);
        let head = object_id(&head).then_some(head);
        let head = head.ok_or(NotCompared::Failed)?;
        Ok(Read::Commit(Box::new(Tip {
            commit: head.clone(),
            head,
            dirty: Vec::new(),
            marks: None,
        })))
    }
}

/// One file of a `git diff-tree --raw`: its objects before and after, when they are there.
pub(super) struct Listed<'a> {
    pub(super) path: &'a [u8],
    pub(super) was: Option<&'a str>,
    pub(super) now: Option<&'a str>,
    /// One of them is a submodule's commit, which no merge reads.
    pub(super) link: bool,
}

/// The files of `git diff-tree --raw -z`'s output: `:<mode> <mode> <id> <id> <letter>`, then the
/// path, each ended by a NUL. An object that is not a file's has no id here.
pub(super) fn listed(raw: &[u8]) -> Vec<Listed<'_>> {
    let mut fields = raw.split(|&b| b == 0);
    let mut listed = Vec::new();
    while let (Some(about), Some(path)) = (fields.next(), fields.next()) {
        let about = std::str::from_utf8(about).unwrap_or_default();
        let about = about.trim_start_matches(':');
        let [mode, new_mode, was, now, _] = about.split(' ').collect::<Vec<_>>()[..] else {
            continue;
        };
        let there = |mode: &str| mode != "000000";
        listed.push(Listed {
            path,
            was: there(mode).then_some(was),
            now: there(new_mode).then_some(now),
            link: [mode, new_mode].contains(&"160000"),
        });
    }
    listed
}

/// What became of an uncommitted file in its worktree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Now {
    Gone,
    Changed,
    /// As it was staged.
    Staged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Uncommitted<'a> {
    pub(super) path: &'a [u8],
    pub(super) now: Now,
}

/// The files of `git status --porcelain=v2 -z --no-renames`'s output. An untracked repository (its
/// path ends in a `/`: a worktree inside this one, or a clone) is none of its files, nor is what a
/// restore set aside there (37.13), even staged.
pub(super) fn uncommitted(status: &[u8]) -> Vec<Uncommitted<'_>> {
    let entries = status.split(|&b| b == 0).filter_map(|entry| {
        // Where its mode in the worktree is, and its path: a changed file has three modes and two
        // ids, one with a merge's conflict four and three.
        let (mode, path) = match entry.first()? {
            b'?' => {
                let path = entry.get(2..)?;
                let now = Now::Changed;
                let none = path.ends_with(b"/") || set_aside(path);
                return (!none).then_some(Uncommitted { path, now });
            }
            b'1' => (5, 8),
            b'u' => (6, 10),
            _ => return None,
        };
        let fields: Vec<&[u8]> = entry.splitn(path + 1, |&b| b == b' ').collect();
        let path = *fields.get(path)?;
        let now = match (fields.get(1)?, *fields.get(mode)?) {
            (_, b"000000") => Now::Gone,
            (&[b'A', _], _) if set_aside(path) => Now::Gone,
            (&[_, b'.'], _) => Now::Staged,
            _ => Now::Changed,
        };
        Some(Uncommitted { path, now })
    });
    entries.collect()
}

/// Copies the regular file at `from`, a link followed, over `to`; whether there is one. An error
/// for more than `most` bytes, or for anything else there (a FIFO would be waited on for ever).
pub(super) fn copied(from: &Path, to: &Path, most: u64) -> io::Result<bool> {
    let opened = std::fs::canonicalize(from).and_then(|path| {
        let file = crate::changes::open_nonblocking(&path)?;
        let regular = file.metadata()?.is_file();
        let file = regular.then_some(file);
        file.ok_or_else(|| io::Error::other("not a regular file"))
    });
    let file = match opened {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        opened => opened?,
    };
    let mut options = std::fs::OpenOptions::new();
    let options = options.write(true).create(true).truncate(true);
    let mut to = crate::mode::private(options).open(to)?;
    let bytes = io::copy(&mut file.take(most.saturating_add(1)), &mut to)?;
    let fits = (bytes <= most).then_some(true);
    fits.ok_or_else(|| io::Error::other(format!("larger than {most} bytes")))
}

/// The object folder of a run's merges, which reads the store's objects: nothing in it is needed
/// once a merge has said its conflicts.
pub(super) fn merged_objects(store: &Store) -> PathBuf {
    store.dir.join("merged")
}

/// Makes [`merged_objects`] anew.
pub(super) fn new_merged_objects(store: &Store) -> io::Result<()> {
    let info = merged_objects(store).join("info");
    std::fs::create_dir_all(&info)?;
    let mut line = store.bare().join("objects").into_os_string();
    line.push("\n");
    crate::wrapper::write_atomic(&info.join("alternates"), line.as_encoded_bytes(), 0o600)
}

/// A file git says is in conflict.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Conflict {
    pub(super) path: Vec<u8>,
    /// The versions of it git could not merge, as git names them ([`hashed`]): where it was, and
    /// what each side made of it.
    pub(super) versions: Vec<u64>,
}

/// What `git merge-tree --write-tree --no-messages -z` said: 0 is a clean merge (`Some(None)`) and
/// 1 one with conflicts, both printing the merged tree first, then `<mode> <id> <stage>\t<path>`
/// for each version of each file in conflict, every one ended by a NUL. A 1 that printed no tree is
/// a failure (`None`): git also ends so on a commit it cannot read. The files are in the order of
/// their paths.
pub(super) fn merged(code: Option<i32>, out: &[u8]) -> Option<Option<Vec<Conflict>>> {
    let mut fields = out.split(|&b| b == 0).filter(|name| !name.is_empty());
    let tree = fields.next().unwrap_or_default();
    if !object_id(&String::from_utf8_lossy(tree)) {
        return None;
    }
    if code == Some(0) {
        return Some(None);
    }
    let mut files: BTreeMap<&[u8], Vec<u64>> = BTreeMap::new();
    for field in fields {
        let tab = field.iter().position(|&b| b == b'\t')?;
        let (version, path) = field.split_at(tab);
        files.entry(&path[1..]).or_default().push(hashed(version));
    }
    let files = files.into_iter().map(|(path, versions)| Conflict {
        path: path.to_vec(),
        versions,
    });
    Some(Some(files.collect()))
}

/// The line of git's attributes that has the file at `path`, and no other, not merged: from the
/// repository's root, in double quotes, with what a pattern gives a meaning escaped, then what the
/// quotes do. `None` for a name with a line's end, or too long for git to follow it ([`RULE`]).
pub(super) fn rule(path: &[u8]) -> Option<Vec<u8>> {
    let mut rule = b"\"/".to_vec();
    for &b in path {
        match b {
            b'\n' => return None,
            b'\\' => rule.extend(br"\\\\"),
            b'*' | b'?' | b'[' | b']' => rule.extend([b'\\', b'\\', b]),
            b' '..=b'~' if b != b'"' => rule.push(b),
            _ => rule.extend(format!("\\{b:03o}").as_bytes()),
        }
    }
    rule.extend(b"\" -merge\n");
    (rule.len() <= RULE).then_some(rule)
}

/// `out`'s text, trimmed.
pub(super) fn text(out: &[u8]) -> String {
    String::from_utf8_lossy(out.trim_ascii()).into_owned()
}

/// The version of git its `git version` output `out` names, 0.0 when none is: "git version 2.39.5
/// (Apple Git-154)".
pub(super) fn version(out: &[u8]) -> (u32, u32) {
    let out = text(out);
    let version = out.split_whitespace().nth(2).unwrap_or_default();
    let mut parts = version.split('.').map(|part| part.parse::<u32>().ok());
    let mut next = || parts.next().flatten().unwrap_or(0);
    (next(), next())
}

/// What `files` of `dir` look like now (size and time of change): `None` when one changed since
/// `since`, or [`SLACK`] before it, as it may have been read before that.
pub(super) fn marks(dir: &Path, files: &[Vec<u8>], since: Option<SystemTime>) -> Option<u64> {
    let now = SystemTime::now();
    let mut hasher = DefaultHasher::new();
    for file in files {
        let meta = std::fs::symlink_metadata(dir.join(git::os_string(file))).ok();
        let at = meta.as_ref().and_then(|meta| meta.modified().ok());
        let during = |since: SystemTime| at.is_some_and(|at| (since - SLACK..=now).contains(&at));
        if since.is_some_and(during) {
            return None;
        }
        (meta.map(|meta| meta.len()), at).hash(&mut hasher);
    }
    Some(hasher.finish())
}

/// Tells the store where the history of `repo` ends when it is a shallow clone, as `repo`'s own
/// `shallow` file does: else a missing parent would fail every merge.
pub(super) fn shallow(repo: &Repo, store: &Store) -> io::Result<()> {
    let own = store.bare().join("shallow");
    if copied(&repo.common.join("shallow"), &own, SHALLOW_LIMIT)? {
        return Ok(());
    }
    match std::fs::remove_file(own) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

//! Installing, updating and removing plugins (31.2i, `docs/spike/plugins.md` §6, §7). Nothing is
//! installed until the user confirms what the install dialog shows ([`review`]): the plugin is
//! fetched (a folder as it is, a Git URL cloned at a tag), checked as `hive plugin check` checks
//! it, its declared files copied into a hidden folder of `~/.hive/plugins` and checked again
//! there; confirmed ([`confirm`]), that folder is renamed into place and `plugins.json` gets its
//! entry. A dev plugin (`hive plugin dev`) is loaded in place: never copied, never deleted.
//!
//! The entry records the keys of the secrets the plugin declares (R32.5.13): removing it gives
//! back every key recorded, whatever its manifest says then (a broken folder, a key an update
//! stopped declaring), and an update gives back the keys it no longer declares, for the
//! service to delete from the Keychain ([`forgotten`] once they are).
//!
//! Git always runs with separate arguments ([`clone_args`], [`list_args`]): `https://` only,
//! every other protocol refused by git itself, no hooks, no submodules, no LFS, no prompt. A
//! clone is made without its files; they are written only once the tree git lists passed the
//! folder's limits ([`tree`]), so no more than those limits is ever checked out. What the clone
//! itself receives (the commit's pack) is bounded by its time only ([`CLONE_TIME`]): a server
//! can send a large pack in that time, removed with the clone's folder.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use hive_protocol::plugin::{
    Permissions, PluginChange, PluginFrom, PluginPermission, PluginReview, PluginSource,
    PluginUpdate,
};

use super::listed::Entry as Listed;
use super::manifest::SettingKind;
use super::store::SECRETS_LIMIT;
use super::{
    DEPTH_LIMIT, FILE_COUNT, FOLDER_LIMIT, Installed, Origin, WASM, WASM_LIMIT, adds, check_from,
    clip, describe, is_id, manifest,
};
use crate::git::{self, Stdout};

/// The most characters of a Git URL.
pub const URL_LIMIT: usize = manifest::URL_LIMIT;
/// The most characters of a tag.
pub const REF_LIMIT: usize = 128;
/// The longest a clone may take.
pub const CLONE_TIME: Duration = Duration::from_secs(120);
/// The longest `git ls-remote` may take.
pub const LIST_TIME: Duration = Duration::from_secs(30);
/// The most bytes `git ls-remote` and `git clone` may print.
const OUTPUT_LIMIT: u64 = 1024 * 1024;
/// The most installs waiting for the user's answer; a newer one drops the oldest.
pub const REVIEW_LIMIT: usize = 8;
/// The files besides the declared ones an install copies, when there.
pub const EXTRAS: [&str; 2] = ["README.md", "LICENSE"];
/// The hidden folders of `~/.hive/plugins` an install or a removal is working in; the catalog
/// skips them (hidden), and [`sweep`] removes those a service that ended left.
const STAGING: &str = ".install-";
const FETCHING: &str = ".fetch-";
const LEAVING: &str = ".remove-";

/// Every remote git call's first arguments (spike §7.1): only `https` (a URL rewritten by the
/// user's config to another protocol is refused by git), and no hook run.
const SAFE: [&str; 6] = [
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "protocol.allow=never",
    "-c",
    "protocol.https.allow=always",
];

/// Why the Git URL `url` is refused: anything but `https://<host>/…`, with no credentials in
/// it, no space or control character, at most [`URL_LIMIT`] characters.
pub fn git_url(url: &str) -> Result<(), String> {
    let refused = |why: &str| Err(format!("{}: {why}", clip(url)));
    let Some(rest) = url.strip_prefix("https://") else {
        return refused("only https:// Git URLs are installed");
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host_ok = |b: u8| b.is_ascii_alphanumeric() || b"-.:[]".contains(&b);
    if url.chars().count() > URL_LIMIT {
        refused("longer than 512 characters")
    } else if url
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        refused("a URL has no spaces, control characters or backslashes")
    } else if host.contains('@') {
        refused("a URL with a user name or password is not installed")
    } else if host.is_empty() || !host.bytes().all(host_ok) {
        refused("not a host name")
    } else {
        Ok(())
    }
}

/// A tag git may be asked to clone: 1 to [`REF_LIMIT`] letters, digits, `.`, `_`, `-` and
/// `/`, never starting with `-`, `.` or `/`, with no `..` or `//`, not ending in `/`, `.` or
/// `.lock`.
pub fn is_tag(text: &str) -> bool {
    let first = text.bytes().next();
    first.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
        && text.len() <= REF_LIMIT
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b))
        && !text.contains("..")
        && !text.contains("//")
        && !text.ends_with('/')
        && !text.ends_with('.')
        && !text.ends_with(".lock")
}

/// `git clone` of `url` at the tag `reference` into `into`: one commit, no other tag, no
/// submodule.
pub fn clone_args(url: &str, reference: &str, into: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = SAFE.iter().map(OsString::from).collect();
    let clone = [
        "clone",
        "--depth",
        "1",
        "--no-tags",
        "--no-recurse-submodules",
        "--no-checkout",
        "--branch",
        reference,
        "--",
        url,
    ];
    args.extend(clone.iter().map(OsString::from));
    args.push(into.as_os_str().to_owned());
    args
}

/// A local git call on a clone with the same first arguments as a remote one (no hook).
pub fn local_args(args: &[&str]) -> Vec<OsString> {
    let mut all: Vec<OsString> = SAFE.iter().map(OsString::from).collect();
    all.extend(args.iter().map(OsString::from));
    all
}

/// The most bytes of a path in a clone's tree.
pub const PATH_LIMIT: usize = 1024;

/// Why the tree of a clone, as `git ls-tree -r -l -z HEAD` listed it, is refused before any of
/// it is written: a link or a submodule, a path more than [`DEPTH_LIMIT`] folders deep or longer
/// than [`PATH_LIMIT`] bytes, more than [`FILE_COUNT`] files and folders, a file larger than
/// [`WASM_LIMIT`] (the largest a plugin's file may be) or more than [`FOLDER_LIMIT`] bytes in
/// all. Each entry costs at most its depth in folders recorded, never more.
pub fn tree(listed: &[u8]) -> Result<(), String> {
    let (mut files, mut bytes) = (0usize, 0u64);
    let mut folders = BTreeSet::new();
    for entry in listed.split(|b| *b == 0).filter(|entry| !entry.is_empty()) {
        let text = String::from_utf8_lossy(entry);
        let (meta, path) = text.split_once('\t').unwrap_or((&text, ""));
        let mut parts = meta.split(' ').filter(|part| !part.is_empty());
        let (mode, kind) = (parts.next().unwrap_or_default(), parts.next());
        let size = parts.nth(1).and_then(|size| size.parse::<u64>().ok());
        let shown = clip(path);
        match (mode, kind, size) {
            ("120000", ..) => return Err(format!("{shown}: a link (a plugin holds no links)")),
            ("160000", ..) => return Err(format!("{shown}: a submodule (a plugin holds none)")),
            (_, Some("blob"), Some(size)) if size > WASM_LIMIT => {
                return Err(format!("{shown}: larger than {WASM_LIMIT} bytes"));
            }
            (_, Some("blob"), Some(size)) => bytes = bytes.saturating_add(size),
            _ => return Err(format!("{}: not a file git lists", clip(&text))),
        }
        // Bounded before its folders are counted: no deeper than the walk reads, no longer
        // than a plugin's path needs.
        if path.matches('/').count() > DEPTH_LIMIT {
            return Err(format!("{shown}: more than {DEPTH_LIMIT} folders deep"));
        }
        if path.len() > PATH_LIMIT {
            return Err(format!("{shown}: a path longer than {PATH_LIMIT} bytes"));
        }
        files += 1;
        // Up to the first folder already counted (those above it are too): at most
        // DEPTH_LIMIT folders for each entry, counted before the next is read.
        let mut at = path;
        while let Some((folder, _)) = at.rsplit_once('/') {
            if !folders.insert(folder.to_owned()) {
                break;
            }
            at = folder;
        }
        if files + folders.len() > FILE_COUNT {
            return Err(format!("more than {FILE_COUNT} files and folders"));
        }
        if bytes > FOLDER_LIMIT {
            return Err(format!("larger than {FOLDER_LIMIT} bytes"));
        }
    }
    Ok(())
}

/// `git ls-remote` of `url`'s tags, without their peeled lines.
pub fn list_args(url: &str) -> Vec<OsString> {
    let mut args: Vec<OsString> = SAFE.iter().map(OsString::from).collect();
    let list = ["ls-remote", "--tags", "--refs", "--", url];
    args.extend(list.iter().map(OsString::from));
    args
}

/// A stable version tag's numbers: `v1.2.3` (no pre-release).
pub fn tag_version(tag: &str) -> Option<(u64, u64, u64)> {
    let ((core, release), _) = (rank(tag.strip_prefix('v')?)?, ());
    release.then_some(core)
}

/// A version's numbers and whether it is a release: `1.2.3` comes after `1.2.3-rc.1`, which
/// comes after `1.2.2`.
pub fn rank(text: &str) -> Option<((u64, u64, u64), bool)> {
    if !manifest::is_version(text) {
        return None;
    }
    let (core, release) = match text.split_once('-') {
        Some((core, _)) => (core, false),
        None => (text, true),
    };
    // `is_version` checked each part is a number.
    let mut parts = core.split('.').map(|part| part.parse::<u64>().ok());
    Some(((parts.next()??, parts.next()??, parts.next()??), release))
}

/// The highest stable version tag (`vX.Y.Z`) `git ls-remote --tags --refs` printed.
pub fn latest(listed: &str) -> Option<String> {
    let tags = listed
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter_map(|(_, name)| name.strip_prefix("refs/tags/"));
    tags.filter_map(|tag| tag_version(tag).map(|version| (version, tag)))
        .max()
        .map(|(_, tag)| tag.to_owned())
}

/// How an install runs git and removes a folder: the system's ([`System`]), or a test's that
/// fails one step.
pub trait Runner {
    /// Git `args` in `dir`, within `time`: what it printed, at most 1 MiB.
    fn git(&self, dir: &Path, args: &[OsString], time: Duration) -> Result<Vec<u8>, String>;
    /// Removes the folder `path` and what it holds.
    fn remove(&self, path: &Path) -> io::Result<()>;
}

/// The system's git, with `env` added to its environment (the tests' own git config).
pub struct System<'a> {
    pub env: &'a [(&'a str, &'a OsStr)],
}

impl Runner for System<'_> {
    fn git(&self, dir: &Path, args: &[OsString], time: Duration) -> Result<Vec<u8>, String> {
        remote_git(dir, args, time, self.env, &|| false)
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        fs::remove_dir_all(path)
    }
}

/// [`System`] for an install the user may cancel (39.12f): what git does then is killed.
pub struct Cancellable<'a> {
    pub system: System<'a>,
    /// Whether it was: asked again and again while git runs.
    pub cancelled: &'a (dyn Fn() -> bool + Sync),
}

impl Runner for Cancellable<'_> {
    fn git(&self, dir: &Path, args: &[OsString], time: Duration) -> Result<Vec<u8>, String> {
        remote_git(dir, args, time, self.system.env, self.cancelled)
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        self.system.remove(path)
    }
}

/// Why an install the user cancelled ended.
pub const CANCELLED: &str = "It was cancelled";

/// Runs git `args` in `dir` within `time`, never prompting, `env` added to its environment, until
/// it is `cancelled`.
fn remote_git(
    dir: &Path,
    args: &[OsString],
    time: Duration,
    env: &[(&str, &OsStr)],
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>, String> {
    let mut command = git::command(dir).map_err(text)?;
    command
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LFS_SKIP_SMUDGE", "1");
    command.envs(env.iter().copied());
    let shown: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
    let keep = Stdout::Max(OUTPUT_LIMIT);
    let failed = |e| clip_long(&text(e));
    let mut enough = |_: &[u8]| cancelled();
    let ran = git::ran_until(command, "git", &shown, &[], keep, time, &mut enough);
    let ran = ran.map_err(failed)?;
    if ran.cut {
        return Err(CANCELLED.into());
    }
    let done = git::checked(ran, "git", &shown, &[0], keep).map_err(failed)?;
    Ok(done.out)
}

/// An error's text.
fn text(e: io::Error) -> String {
    e.to_string()
}

/// `text` cut at 512 characters: git's own errors can be long.
fn clip_long(text: &str) -> String {
    match text.char_indices().nth(512) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

/// The highest stable version tag of `url`.
pub fn latest_tag(dir: &Path, url: &str, git: &dyn Runner) -> Result<String, String> {
    git_url(url)?;
    let listed = git.git(dir, &list_args(url), LIST_TIME)?;
    latest(&String::from_utf8_lossy(&listed))
        .ok_or_else(|| format!("{} has no version tag (v1.2.3)", clip(url)))
}

/// A number for a hidden folder's or a review's name, never the same twice in this process.
fn next() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// A new review's number.
pub fn number() -> u64 {
    next()
}

/// A hidden folder of `dir` for work in progress, named `<prefix><pid>-<n>`.
fn hidden(dir: &Path, prefix: &str) -> PathBuf {
    dir.join(format!("{prefix}{}-{}", std::process::id(), next()))
}

/// What was fetched: the folder to check, the hidden folder to remove afterwards (a clone),
/// and where it came from.
struct Fetched {
    folder: PathBuf,
    temporary: Option<PathBuf>,
    source: PluginSource,
    origin: Origin,
}

/// Fetches `from` into `dir` (`~/.hive/plugins`): a folder is taken as it is; a Git URL is
/// cloned at its tag (the highest version tag when none is named) into a hidden folder
/// ([`clone`]).
fn fetch(dir: &Path, from: &PluginFrom, git: &dyn Runner) -> Result<Fetched, String> {
    match from {
        PluginFrom::Folder { path } => {
            let folder = located(path)?;
            Ok(Fetched {
                source: PluginSource::Folder {
                    path: folder.to_string_lossy().into_owned(),
                },
                folder,
                temporary: None,
                origin: Origin::Outside,
            })
        }
        PluginFrom::Git { url, reference } => {
            git_url(url)?;
            let reference = match reference {
                Some(tag) if is_tag(tag) => tag.clone(),
                Some(tag) => return Err(format!("{}: not a tag's name", clip(tag))),
                None => latest_tag(dir, url, git)?,
            };
            let into = hidden(dir, FETCHING);
            match clone(dir, url, &reference, &into, git) {
                Ok(commit) => Ok(Fetched {
                    folder: into.clone(),
                    temporary: Some(into),
                    source: PluginSource::Git {
                        url: url.clone(),
                        reference,
                        commit,
                    },
                    origin: Origin::Outside,
                }),
                Err(why) => {
                    let _ = git.remove(&into);
                    Err(why)
                }
            }
        }
    }
}

/// Clones `url` at `reference` into `into` without its files, reads its commit, lists its tree
/// and refuses it past the folder's limits ([`tree`]); only then writes its files, and drops
/// its `.git`, so it is checked as the files it holds. Each failure says which step failed.
fn clone(
    dir: &Path,
    url: &str,
    reference: &str,
    into: &Path,
    git: &dyn Runner,
) -> Result<String, String> {
    let shown = format!("{} at {}", clip(url), clip(reference));
    let args = clone_args(url, reference, into);
    git.git(dir, &args, CLONE_TIME)
        .map_err(|why| format!("Cannot clone {shown}: {why}"))?;
    let head = git.git(into, &local_args(&["rev-parse", "HEAD"]), git::TIME_LIMIT);
    let head = head.map_err(|why| format!("Cannot read the commit of {shown}: {why}"))?;
    let listing = ["ls-tree", "-r", "-l", "-z", "HEAD"];
    let listed = git.git(into, &local_args(&listing), LIST_TIME);
    let listed = listed.map_err(|why| format!("Cannot list the files of {shown}: {why}"))?;
    tree(&listed).map_err(|why| format!("{shown} is not installed: {why}"))?;
    let checkout = ["checkout", "-q", "HEAD", "--", "."];
    let written = git.git(into, &local_args(&checkout), CLONE_TIME);
    written.map_err(|why| format!("Cannot write the files of {shown}: {why}"))?;
    let dropped = git.remove(&into.join(".git"));
    dropped.map_err(|e| format!("Cannot remove the .git of {shown}: {e}"))?;
    Ok(String::from_utf8_lossy(&head).trim().to_owned())
}

/// `path` as an absolute folder, links resolved.
pub fn located(path: &str) -> Result<PathBuf, String> {
    if !Path::new(path).is_absolute() {
        return Err(format!("{}: not an absolute folder", clip(path)));
    }
    crate::paths::canonical(Path::new(path)).map_err(|e| format!("{}: {e}", clip(path)))
}

/// An install waiting for the user's answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    pub id: String,
    pub source: PluginSource,
    /// The checked copy, moved into place when confirmed; `None` for a dev plugin.
    pub staged: Option<PathBuf>,
    /// What its manifest asks.
    pub asked: Permissions,
    /// What it asks that the installed version did not (all it asks for a new one): granted
    /// when confirmed, with what the user had granted before.
    pub newly: Permissions,
    /// The kinds the user had turned off (asked by the installed version, none of it granted):
    /// they stay off, whatever the update asks of them.
    pub off: Permissions,
    /// The keys of the `secret` settings its manifest declares: recorded when confirmed.
    pub secrets: BTreeSet<String>,
    /// Whether Hive's list names it (39.12f): recorded when confirmed.
    pub from_list: bool,
}

/// The installs waiting for the user's answer, by review number.
#[derive(Debug, Default)]
pub struct Reviews {
    pending: BTreeMap<u64, Pending>,
}

impl Reviews {
    /// Keeps `pending` as review `review`, dropping the oldest past [`REVIEW_LIMIT`].
    pub fn keep(&mut self, review: u64, pending: Pending) {
        self.pending.insert(review, pending);
        // One more than the limit at most: they are kept one at a time.
        if self.pending.len() > REVIEW_LIMIT
            && let Some((_, old)) = self.pending.pop_first()
        {
            drop_staged(&old);
        }
    }

    /// Takes review `review` out, to confirm it.
    pub fn take(&mut self, review: u64) -> Option<Pending> {
        self.pending.remove(&review)
    }

    /// Drops review `review` and its copy.
    pub fn cancel(&mut self, review: u64) {
        if let Some(pending) = self.take(review) {
            drop_staged(&pending);
        }
    }

    /// How many wait.
    pub fn len(&self) -> usize {
        self.pending.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}

/// Removes a review's copy, if any.
pub fn drop_staged(pending: &Pending) {
    if let Some(staged) = &pending.staged {
        let _ = fs::remove_dir_all(staged);
    }
}

/// What the installed plugin of the same id was, for an update's dialog: its version and
/// what it asked (for a dev plugin, what it was granted: its folder is already the new one).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Before {
    pub version: String,
    pub asked: Permissions,
}

/// The kinds `before` asked of which `had` holds nothing, as `asked` asks them now: what an
/// update keeps off.
pub fn turned_off(before: &Permissions, had: &Permissions, asked: &Permissions) -> Permissions {
    let list = |before: &[String], had: &[String], asked: &[String]| {
        if !before.is_empty() && had.is_empty() {
            asked.to_vec()
        } else {
            Vec::new()
        }
    };
    Permissions {
        files: before.files && !had.files && asked.files,
        network: list(&before.network, &had.network, &asked.network),
        process: list(&before.process, &had.process, &asked.process),
        agents: before.agents && !had.agents && asked.agents,
        notify: before.notify && !had.notify && asked.notify,
    }
}

/// `granted` without the kinds `off` holds.
pub fn except(granted: &Permissions, off: &Permissions) -> Permissions {
    let list = |granted: &[String], off: &[String]| {
        if off.is_empty() {
            granted.to_vec()
        } else {
            Vec::new()
        }
    };
    Permissions {
        files: granted.files && !off.files,
        network: list(&granted.network, &off.network),
        process: list(&granted.process, &off.process),
        agents: granted.agents && !off.agents,
        notify: granted.notify && !off.notify,
    }
}

/// What of `a` `b` does not hold.
pub fn minus(a: &Permissions, b: &Permissions) -> Permissions {
    let only = |a: &[String], b: &[String]| a.iter().filter(|x| !b.contains(x)).cloned().collect();
    Permissions {
        files: a.files && !b.files,
        network: only(&a.network, &b.network),
        process: only(&a.process, &b.process),
        agents: a.agents && !b.agents,
        notify: a.notify && !b.notify,
    }
}

/// What `a` or `b` holds.
pub fn union(a: &Permissions, b: &Permissions) -> Permissions {
    let both = |a: &[String], b: &[String]| {
        let mut all = a.to_vec();
        all.extend(b.iter().filter(|x| !a.contains(x)).cloned());
        all
    };
    Permissions {
        files: a.files || b.files,
        network: both(&a.network, &b.network),
        process: both(&a.process, &b.process),
        agents: a.agents || b.agents,
        notify: a.notify || b.notify,
    }
}

/// Fetches and checks `from` for the install dialog, nothing installed. `dir` is
/// `~/.hive/plugins`, `file` `plugins.json`; `before` says what the installed plugin of an id
/// was (from the catalog). A plugin with no problem is copied into a hidden folder of `dir`
/// and checked there again, its code by `checker` (`hive-plugins`, when it is there, as `hive
/// plugin check` does), and comes back with its [`Pending`] to keep as review `review`.
pub fn review(
    dir: &Path,
    file: &Path,
    from: &PluginFrom,
    before: &dyn Fn(&str) -> Option<Before>,
    (review, checker): (u64, &Path),
    git: &dyn Runner,
) -> Result<(PluginReview, Option<Pending>), String> {
    let fetched = fetch(dir, from, git)?;
    let made = examine(dir, file, &fetched, before, (review, checker));
    if let Some(temporary) = &fetched.temporary {
        let _ = git.remove(temporary);
    }
    made
}

/// `hive plugin dev <folder>`'s review: the plugin loaded in place from `folder`.
pub fn review_dev(
    dir: &Path,
    file: &Path,
    folder: &str,
    before: &dyn Fn(&str) -> Option<Before>,
    (review, checker): (u64, &Path),
) -> Result<(PluginReview, Option<Pending>), String> {
    let folder = located(folder)?;
    let fetched = Fetched {
        source: PluginSource::Dev {
            path: folder.to_string_lossy().into_owned(),
        },
        folder,
        temporary: None,
        origin: Origin::Dev,
    };
    examine(dir, file, &fetched, before, (review, checker))
}

/// What a review `made`, refused, its copy removed, when `list` withdrew that very plugin: its Git
/// address does not bring it back, nor the one it had when the list installed it (`listed`: the
/// plugins it did).
pub fn unless_withdrawn(
    list: &super::listed::List,
    listed: &BTreeSet<String>,
    (mut review, pending): (PluginReview, Option<Pending>),
) -> (PluginReview, Option<Pending>) {
    let git = matches!(review.source, PluginSource::Git { .. });
    let from = (&review.source, git && listed.contains(&review.id));
    let withdrawn = list.withdrawn(&review.id, &review.version, from);
    let Some(withdrawn) = withdrawn else {
        return (review, pending);
    };
    review.problems.push(withdrawn.says());
    pending.iter().for_each(drop_staged);
    (review, None)
}

/// Fetches and checks the plugin `entry` of Hive's list (39.12f), to install at once: its page said
/// what [`review`]'s dialog says. Its files must be at the listed commit, and its manifest the very
/// bytes of the listed one; else nothing is kept, with why. `entry` was found right by the list.
pub fn review_listed(
    dir: &Path,
    file: &Path,
    entry: &Listed,
    before: &dyn Fn(&str) -> Option<Before>,
    (review, checker): (u64, &Path),
    git: &dyn Runner,
) -> Result<Pending, String> {
    let into = hidden(dir, FETCHING);
    let done = listed(dir, file, entry, &into, git).and_then(|source| {
        let fetched = Fetched {
            folder: into.clone(),
            temporary: None,
            source,
            origin: Origin::Listed,
        };
        let (shown, pending) = examine(dir, file, &fetched, before, (review, checker))?;
        pending.ok_or_else(|| shown.problems.first().cloned().unwrap_or_default())
    });
    let _ = git.remove(&into);
    done
}

/// Writes the listed plugin `entry`'s files in the new folder `into`: where they are from.
fn listed(
    dir: &Path,
    file: &Path,
    entry: &Listed,
    into: &Path,
    git: &dyn Runner,
) -> Result<PluginSource, String> {
    let Some(source) = &entry.source else {
        let made = crate::mode::folder(&mut fs::DirBuilder::new(), 0o700)
            .create(into)
            .and_then(|()| fs::write(into.join(manifest::FILE), &entry.text));
        made.map_err(|e| format!("Cannot write the plugin: {e}"))?;
        return Ok(PluginSource::List {});
    };
    let commit = clone(dir, &source.url, &source.tag, into, git)?;
    if commit != source.commit {
        return Err(format!(
            "{} is not the commit Hive's list names any more, so it was not installed",
            clip(&source.tag)
        ));
    }
    let manifest = super::read(&into.join(manifest::FILE), super::MANIFEST_LIMIT);
    if manifest.ok().as_deref() != Some(entry.text.as_bytes()) {
        let why = "Its manifest is not the one in Hive's list, so it was not installed";
        return Err(why.into());
    }
    // The same repository, as it was written when it was installed: this is its next update.
    let (installed, _) = Installed::load(file);
    let was = installed.plugins.get(&entry.id).map(|entry| &entry.source);
    let url = match was {
        Some(PluginSource::Git { url, .. }) if entry.of(url) => url.clone(),
        _ => source.url.clone(),
    };
    Ok(PluginSource::Git {
        url,
        reference: source.tag.clone(),
        commit,
    })
}

/// [`review`] of what was fetched.
fn examine(
    dir: &Path,
    file: &Path,
    fetched: &Fetched,
    before: &dyn Fn(&str) -> Option<Before>,
    (number, checker): (u64, &Path),
) -> Result<(PluginReview, Option<Pending>), String> {
    let dev = matches!(fetched.source, PluginSource::Dev { .. });
    let origin = fetched.origin;
    let checked = check_from(&fetched.folder, origin);
    let Some(manifest) = checked.manifest.clone() else {
        let why = checked.problems.first().cloned().unwrap_or_default();
        return Err(format!("Not a plugin: {why}"));
    };
    let id = manifest.id.clone();
    let mut problems = checked.problems.clone();
    if !is_id(&id) {
        // Its own problem already says why; nothing is copied under a name that is not an id.
        return Ok((
            dialog(&manifest, checked.code, fetched, problems, None, number),
            None,
        ));
    }
    let (installed, _) = Installed::load(file);
    let from = (&fetched.source, origin == Origin::Listed);
    problems.extend(installed.taken(&id, from));
    problems.extend(copied_by_hand(dir, &installed, &id).filter(|_| !dev));
    let entry = installed.plugins.get(&id);
    // An installed one not in the catalog: what it was granted stands for what it asked.
    let before = entry.map(|entry| {
        before(&id).unwrap_or_else(|| Before {
            version: String::new(),
            asked: entry.granted.clone(),
        })
    });
    let asked = manifest.permissions.clone();
    let previous = before
        .as_ref()
        .map_or_else(Permissions::default, |b| b.asked.clone());
    let had = entry.map_or_else(Permissions::default, |entry| entry.granted.clone());
    let off = turned_off(&previous, &had, &asked);
    let change = before.as_ref().map(|before| PluginChange {
        version: before.version.clone(),
        asks: describe(&except(&minus(&asked, &before.asked), &off)),
        drops: describe(&minus(&before.asked, &asked)),
        off: describe(&off),
    });
    let mut staged = None;
    if problems.is_empty() && !dev {
        let into = hidden(dir, STAGING);
        problems.extend(stage(
            (&fetched.folder, origin),
            &manifest,
            checked.code,
            &into,
        ));
        staged = Some(into);
    }
    // The code last, in the folder installed (31.2f): it compiles the component.
    let code = staged.as_deref().unwrap_or(&fetched.folder).join(WASM);
    if problems.is_empty() && checked.code && checker.is_file() {
        problems.extend(super::check_code(checker, &code).err());
    }
    let shown = dialog(&manifest, checked.code, fetched, problems, change, number);
    let secret = |setting: &&manifest::Setting| setting.kind == SettingKind::Secret;
    let secrets = manifest.settings.iter().filter(secret);
    let pending = Pending {
        secrets: secrets.map(|setting| setting.key.clone()).collect(),
        id,
        source: fetched.source.clone(),
        staged,
        newly: minus(&asked, &previous),
        off,
        asked,
        from_list: origin == Origin::Listed,
    };
    if shown.problems.is_empty() {
        Ok((shown, Some(pending)))
    } else {
        drop_staged(&pending);
        Ok((shown, None))
    }
}

/// Why `id` can't be installed over what is in `dir`: a folder of that id that Hive did not
/// install (copied there by hand), which an install would replace.
fn copied_by_hand(dir: &Path, installed: &Installed, id: &str) -> Option<String> {
    let there = fs::symlink_metadata(dir.join(id)).is_ok();
    (there && !installed.plugins.contains_key(id)).then(|| {
        format!("~/.hive/plugins/{id} exists and was not installed by Hive: remove it first")
    })
}

/// Copies the plugin `manifest` declares from `folder` into `into` and checks the copy again:
/// its problems, and one when it is not what was checked (`folder` changed meanwhile).
fn stage(
    (folder, origin): (&Path, Origin),
    manifest: &manifest::Manifest,
    code: bool,
    into: &Path,
) -> Vec<String> {
    match copy(folder, manifest, code, into).map(|()| check_from(into, origin)) {
        Ok(again) if again.manifest.as_ref() == Some(manifest) => again.problems,
        Ok(_) => vec!["the plugin changed while it was copied: try again".into()],
        Err(e) => vec![format!("cannot copy the plugin: {e}")],
    }
}

/// The install dialog of `manifest`.
fn dialog(
    manifest: &manifest::Manifest,
    code: bool,
    fetched: &Fetched,
    problems: Vec<String>,
    update: Option<PluginChange>,
    review: u64,
) -> PluginReview {
    PluginReview {
        review,
        id: manifest.id.clone(),
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        description: manifest.description.clone(),
        source: fetched.source.clone(),
        adds: adds(manifest, code),
        asks: describe(&manifest.permissions),
        problems: super::capped(problems),
        update,
    }
}

/// Copies the files `manifest` declares from `folder` into the new folder `into` (0700): the
/// manifest, its grammars and themes, `plugin.wasm` when `code`, and [`EXTRAS`] when they are
/// regular files. Each is read only while it is a regular file (never through a link).
fn copy(folder: &Path, manifest: &manifest::Manifest, code: bool, into: &Path) -> io::Result<()> {
    let mut files: Vec<String> = vec![manifest::FILE.to_owned()];
    files.extend(manifest.grammars.iter().cloned());
    files.extend(manifest.themes.iter().cloned());
    if code {
        files.push(WASM.to_owned());
    }
    for extra in EXTRAS {
        if fs::symlink_metadata(folder.join(extra)).is_ok_and(|meta| meta.is_file()) {
            files.push(extra.to_owned());
        }
    }
    let make =
        |dir: &Path| crate::mode::folder(fs::DirBuilder::new().recursive(true), 0o700).create(dir);
    make(into)?;
    for name in files {
        let bytes = super::read(&folder.join(&name), FOLDER_LIMIT)?;
        let target = into.join(&name);
        make(target.parent().unwrap_or(into))?;
        let mut options = fs::OpenOptions::new();
        let mut out =
            crate::mode::create(options.write(true).create_new(true), 0o600).open(&target)?;
        io::Write::write_all(&mut out, &bytes)?;
    }
    Ok(())
}

/// Installs `pending` (the user confirmed it): its copy renamed into `dir` (the installed
/// folder of the same id moved aside first, then removed), then its `plugins.json` entry
/// written: switched on (an update keeps the user's switch), granted what it asks that the
/// installed version did not, with what the user had granted it before, its secrets recorded.
/// The keys recorded before that it no longer declares come back, to delete: they stay
/// recorded (after its own, up to [`SECRETS_LIMIT`]) until [`forgotten`].
pub fn confirm(dir: &Path, file: &Path, pending: &Pending) -> Result<BTreeSet<String>, String> {
    let (mut installed, _) = Installed::load(file);
    let dev = matches!(pending.source, PluginSource::Dev { .. });
    let by_hand = copied_by_hand(dir, &installed, &pending.id).filter(|_| !dev);
    let from = (&pending.source, pending.from_list);
    if let Some(why) = installed.taken(&pending.id, from).or(by_hand) {
        drop_staged(pending);
        return Err(why);
    }
    if let Some(staged) = &pending.staged {
        place(dir, &pending.id, staged).map_err(|e| {
            drop_staged(pending);
            format!("Cannot install {}: {e}", pending.id)
        })?;
    }
    let previous = installed.plugins.get(&pending.id);
    let had = previous.map_or_else(Permissions::default, |entry| entry.granted.clone());
    let recorded = previous.map(|entry| &entry.secrets).into_iter().flatten();
    let dropped: BTreeSet<String> = (recorded.filter(|key| !pending.secrets.contains(*key)))
        .cloned()
        .collect();
    let room = SECRETS_LIMIT.saturating_sub(pending.secrets.len());
    let mut secrets = pending.secrets.clone();
    secrets.extend(dropped.iter().take(room).cloned());
    let entry = super::Entry {
        secrets,
        enabled: previous.is_none_or(|entry| entry.enabled),
        source: pending.source.clone(),
        from_list: pending.from_list,
        granted: except(
            &union(&had, &pending.newly).within(&pending.asked),
            &pending.off,
        ),
    };
    installed.plugins.insert(pending.id.clone(), entry);
    save(&installed, file).map(|()| dropped)
}

/// Plugin `id`'s secrets `keys` deleted: no longer recorded. `plugins.json` is written only
/// when that changes it.
pub fn forgotten(file: &Path, id: &str, keys: &BTreeSet<String>) -> Result<(), String> {
    let (mut installed, _) = Installed::load(file);
    let Some(entry) = installed.plugins.get_mut(id) else {
        return Ok(());
    };
    let before = entry.secrets.len();
    entry.secrets.retain(|key| !keys.contains(key));
    match entry.secrets.len() == before {
        true => Ok(()),
        false => save(&installed, file),
    }
}

/// Writes `installed` to `file`, or says why not.
fn save(installed: &Installed, file: &Path) -> Result<(), String> {
    let saved = installed.save(file);
    saved.map_err(|e| format!("Cannot save plugins.json: {e}"))
}

/// Renames `staged` to `dir/<id>`, the folder there moved aside first and removed after.
fn place(dir: &Path, id: &str, staged: &Path) -> io::Result<()> {
    let target = dir.join(id);
    let old = match fs::symlink_metadata(&target) {
        Ok(_) => {
            let old = hidden(dir, LEAVING);
            fs::rename(&target, &old)?;
            Some(old)
        }
        // Not there: nothing to move aside. Any other error is said as it is, never taken for
        // "not there".
        Err(e) => match e.kind() {
            io::ErrorKind::NotFound => None,
            _ => return Err(e),
        },
    };
    if let Err(e) = fs::rename(staged, &target) {
        if let Some(old) = &old {
            let _ = fs::rename(old, &target);
        }
        return Err(e);
    }
    if let Some(old) = old {
        // Left behind only when it can't be removed: swept at the next start.
        let _ = fs::remove_dir_all(old);
    }
    Ok(())
}

/// Removes plugin `id`: its `plugins.json` entry, its folder in `dir` (never a dev plugin's
/// own folder) and its data in `data` (`~/.hive/plugins-data`). The keys of the secrets its
/// entry recorded come back, to delete.
pub fn remove(dir: &Path, file: &Path, data: &Path, id: &str) -> Result<BTreeSet<String>, String> {
    if !is_id(id) {
        return Err(format!("{}: not a plugin's id", clip(id)));
    }
    let (mut installed, _) = Installed::load(file);
    let entry = installed.plugins.remove(id);
    let dev = matches!(
        entry.as_ref().map(|entry| &entry.source),
        Some(PluginSource::Dev { .. })
    );
    let folder = dir.join(id);
    let there = match fs::symlink_metadata(&folder) {
        Ok(_) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(format!("Cannot look at ~/.hive/plugins/{id}: {e}")),
    };
    if entry.is_none() && !there {
        return Err(format!("No plugin {id}"));
    }
    if there && !dev {
        // Moved aside first: the catalog never reads it half removed.
        let leaving = hidden(dir, LEAVING);
        let gone = fs::rename(&folder, &leaving).and_then(|()| fs::remove_dir_all(&leaving));
        gone.map_err(|e| format!("Cannot remove {id}: {e}"))?;
    }
    match fs::remove_dir_all(data.join(id)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            return Err(format!("Cannot remove {id}'s data: {e}"));
        }
        _ => {}
    }
    if entry.is_some() {
        save(&installed, file)?;
    }
    Ok(entry.map(|entry| entry.secrets).unwrap_or_default())
}

/// The entry of `id` in `installed`, or why there is none.
fn entry<'a>(installed: &'a mut Installed, id: &str) -> Result<&'a mut super::Entry, String> {
    installed.plugins.get_mut(id).ok_or_else(|| {
        format!(
            "{} was not installed by Hive: install it from its folder",
            clip(id)
        )
    })
}

/// Switches plugin `id` on or off.
pub fn enable(file: &Path, id: &str, enabled: bool) -> Result<(), String> {
    let (mut installed, _) = Installed::load(file);
    entry(&mut installed, id)?.enabled = enabled;
    save(&installed, file)
}

/// Grants (all its manifest `asked` of that kind) or revokes one permission of plugin `id`.
pub fn grant(
    file: &Path,
    id: &str,
    asked: &Permissions,
    permission: PluginPermission,
    granted: bool,
) -> Result<(), String> {
    let (mut installed, _) = Installed::load(file);
    let entry = entry(&mut installed, id)?;
    let held = &mut entry.granted;
    let list = |asked: &[String]| if granted { asked.to_vec() } else { Vec::new() };
    match permission {
        PluginPermission::Files => held.files = granted && asked.files,
        PluginPermission::Network => held.network = list(&asked.network),
        PluginPermission::Process => held.process = list(&asked.process),
        PluginPermission::Agents => held.agents = granted && asked.agents,
        PluginPermission::Notify => held.notify = granted && asked.notify,
    }
    save(&installed, file)
}

/// The newer version tags of the plugins installed from Git (`file`), each compared with its
/// installed version (`version`, from the catalog: a release comes after its pre-releases;
/// none is offered when it is not known), and why one could not be asked.
pub fn updates(
    dir: &Path,
    file: &Path,
    version: &dyn Fn(&str) -> Option<String>,
    git: &dyn Runner,
) -> (Vec<PluginUpdate>, Vec<String>) {
    let (installed, _) = Installed::load(file);
    let (mut found, mut problems) = (Vec::new(), Vec::new());
    for (id, entry) in &installed.plugins {
        let PluginSource::Git { url, .. } = &entry.source else {
            continue;
        };
        match latest_tag(dir, url, git) {
            Ok(tag) => {
                let now = version(id).as_deref().and_then(rank);
                let newer = tag_version(&tag).map(|core| (core, true));
                if now.is_some_and(|now| newer > Some(now)) {
                    found.push(PluginUpdate {
                        id: id.clone(),
                        url: url.clone(),
                        reference: tag,
                    });
                }
            }
            Err(why) => problems.push(format!("{id}: {why}")),
        }
    }
    (found, problems)
}

/// Removes what an install or a removal left in `dir` when the service ended in the middle.
pub fn sweep(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if [STAGING, FETCHING, LEAVING]
            .iter()
            .any(|p| name.starts_with(p))
        {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests;

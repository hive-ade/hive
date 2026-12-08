//! Installing, updating and removing plugins (31.2i, `docs/spike/plugins.md` §6, §7). Nothing is
//! installed until the user confirms what the install dialog shows ([`review`]): the plugin is
//! fetched (a folder as it is, a Git URL cloned at a tag), checked as `hive plugin check` checks
//! it, its declared files copied into a hidden folder of `~/.hive/plugins` and checked again
//! there; confirmed ([`confirm`]), that folder is renamed into place and `plugins.json` gets its
//! entry. A dev plugin (`hive plugin dev`) is loaded in place: never copied, never deleted.
//!
//! Git always runs with separate arguments ([`clone_args`], [`list_args`]): `https://` only,
//! every other protocol refused by git itself, no hooks, no submodules, no LFS, no prompt.

use std::collections::BTreeMap;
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

use super::{FOLDER_LIMIT, Installed, WASM, adds, check, clip, describe, is_id, manifest};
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
        "--branch",
        reference,
        "--",
        url,
    ];
    args.extend(clone.iter().map(OsString::from));
    args.push(into.as_os_str().to_owned());
    args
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
    version(tag.strip_prefix('v')?)
}

/// A stable version's numbers: `1.2.3` (no pre-release).
pub fn version(text: &str) -> Option<(u64, u64, u64)> {
    if !manifest::is_version(text) || text.contains('-') {
        return None;
    }
    let mut parts = text.split('.').map(str::parse::<u64>);
    match (parts.next(), parts.next(), parts.next()) {
        (Some(Ok(major)), Some(Ok(minor)), Some(Ok(patch))) => Some((major, minor, patch)),
        _ => None,
    }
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

/// Runs remote git `args` in `dir` within `time`, never prompting; `env` is added to its
/// environment (the tests' own git config).
fn remote_git(
    dir: &Path,
    args: &[OsString],
    time: Duration,
    env: &[(&str, &OsStr)],
) -> Result<Vec<u8>, String> {
    let mut command = git::command(dir).map_err(|e| e.to_string())?;
    command
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LFS_SKIP_SMUDGE", "1");
    command.envs(env.iter().copied());
    let shown: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
    let keep = Stdout::Max(OUTPUT_LIMIT);
    git::limited(command, "git", &shown, &[], &[0], keep, Some(time))
        .map_err(|e| clip_long(&e.to_string()))
}

/// `text` cut at 512 characters: git's own errors can be long.
fn clip_long(text: &str) -> String {
    match text.char_indices().nth(512) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

/// The highest stable version tag of `url`.
pub fn latest_tag(dir: &Path, url: &str, env: &[(&str, &OsStr)]) -> Result<String, String> {
    git_url(url)?;
    let listed = remote_git(dir, &list_args(url), LIST_TIME, env)?;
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
}

/// Fetches `from` into `dir` (`~/.hive/plugins`): a folder is taken as it is; a Git URL is
/// cloned at its tag (the highest version tag when none is named) into a hidden folder, its
/// `.git` then dropped, so it is checked as the files it holds.
fn fetch(dir: &Path, from: &PluginFrom, env: &[(&str, &OsStr)]) -> Result<Fetched, String> {
    match from {
        PluginFrom::Folder { path } => {
            let folder = located(path)?;
            Ok(Fetched {
                source: PluginSource::Folder {
                    path: folder.to_string_lossy().into_owned(),
                },
                folder,
                temporary: None,
            })
        }
        PluginFrom::Git { url, reference } => {
            git_url(url)?;
            let reference = match reference {
                Some(tag) if is_tag(tag) => tag.clone(),
                Some(tag) => return Err(format!("{}: not a tag's name", clip(tag))),
                None => latest_tag(dir, url, env)?,
            };
            let into = hidden(dir, FETCHING);
            let cloned = remote_git(dir, &clone_args(url, &reference, &into), CLONE_TIME, env)
                .and_then(|_| {
                    let head =
                        git::output_within(&into, &["rev-parse", "HEAD"], &[0], git::TIME_LIMIT);
                    head.map_err(|e| e.to_string())
                })
                .and_then(|head| {
                    fs::remove_dir_all(into.join(".git")).map_err(|e| e.to_string())?;
                    Ok(String::from_utf8_lossy(&head).trim().to_owned())
                });
            match cloned {
                Ok(commit) => Ok(Fetched {
                    folder: into.clone(),
                    temporary: Some(into),
                    source: PluginSource::Git {
                        url: url.clone(),
                        reference,
                        commit,
                    },
                }),
                Err(why) => {
                    let _ = fs::remove_dir_all(&into);
                    Err(why)
                }
            }
        }
    }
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
        while self.pending.len() > REVIEW_LIMIT {
            if let Some((_, old)) = self.pending.pop_first() {
                drop_staged(&old);
            }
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
fn drop_staged(pending: &Pending) {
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
/// and checked there again, and comes back with its [`Pending`] to keep as review `review`.
pub fn review(
    dir: &Path,
    file: &Path,
    from: &PluginFrom,
    before: &dyn Fn(&str) -> Option<Before>,
    review: u64,
    env: &[(&str, &OsStr)],
) -> Result<(PluginReview, Option<Pending>), String> {
    let fetched = fetch(dir, from, env)?;
    let made = examine(dir, file, &fetched, before, review);
    if let Some(temporary) = &fetched.temporary {
        let _ = fs::remove_dir_all(temporary);
    }
    made
}

/// `hive plugin dev <folder>`'s review: the plugin loaded in place from `folder`.
pub fn review_dev(
    dir: &Path,
    file: &Path,
    folder: &str,
    before: &dyn Fn(&str) -> Option<Before>,
    review: u64,
) -> Result<(PluginReview, Option<Pending>), String> {
    let folder = located(folder)?;
    let fetched = Fetched {
        source: PluginSource::Dev {
            path: folder.to_string_lossy().into_owned(),
        },
        folder,
        temporary: None,
    };
    examine(dir, file, &fetched, before, review)
}

/// [`review`] of what was fetched.
fn examine(
    dir: &Path,
    file: &Path,
    fetched: &Fetched,
    before: &dyn Fn(&str) -> Option<Before>,
    number: u64,
) -> Result<(PluginReview, Option<Pending>), String> {
    let checked = check(&fetched.folder);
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
    problems.extend(installed.taken(&id, &fetched.source));
    // An installed one not in the catalog: what it was granted stands for what it asked.
    let before = installed.plugins.get(&id).map(|entry| {
        before(&id).unwrap_or_else(|| Before {
            version: String::new(),
            asked: entry.granted.clone(),
        })
    });
    let asked = manifest.permissions.clone();
    let previous = before
        .as_ref()
        .map_or_else(Permissions::default, |b| b.asked.clone());
    let change = before.as_ref().map(|before| PluginChange {
        version: before.version.clone(),
        asks: describe(&minus(&asked, &before.asked)),
        drops: describe(&minus(&before.asked, &asked)),
    });
    let mut staged = None;
    if problems.is_empty() && !matches!(fetched.source, PluginSource::Dev { .. }) {
        let into = hidden(dir, STAGING);
        problems.extend(stage(&fetched.folder, &manifest, checked.code, &into));
        staged = Some(into);
    }
    let shown = dialog(&manifest, checked.code, fetched, problems, change, number);
    let pending = Pending {
        id,
        source: fetched.source.clone(),
        staged,
        newly: minus(&asked, &previous),
        asked,
    };
    if shown.problems.is_empty() {
        Ok((shown, Some(pending)))
    } else {
        drop_staged(&pending);
        Ok((shown, None))
    }
}

/// Copies the plugin `manifest` declares from `folder` into `into` and checks the copy again:
/// its problems, and one when it is not what was checked (`folder` changed meanwhile).
fn stage(folder: &Path, manifest: &manifest::Manifest, code: bool, into: &Path) -> Vec<String> {
    match copy(folder, manifest, code, into).map(|()| check(into)) {
        Ok(again) if again.manifest.as_ref() == Some(manifest) => again.problems,
        Ok(_) => vec!["the plugin changed while it was copied: try again".into()],
        Err(e) => vec![format!("can't copy the plugin: {e}")],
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
        if let Some(parent) = target.parent() {
            make(parent)?;
        }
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
/// installed version did not, with what the user had granted it before.
pub fn confirm(dir: &Path, file: &Path, pending: &Pending) -> Result<(), String> {
    let (mut installed, _) = Installed::load(file);
    if let Some(why) = installed.taken(&pending.id, &pending.source) {
        drop_staged(pending);
        return Err(why);
    }
    if let Some(staged) = &pending.staged {
        place(dir, &pending.id, staged).map_err(|e| {
            drop_staged(pending);
            format!("Can't install {}: {e}", pending.id)
        })?;
    }
    let previous = installed.plugins.get(&pending.id);
    let had = previous.map_or_else(Permissions::default, |entry| entry.granted.clone());
    let entry = super::Entry {
        enabled: previous.is_none_or(|entry| entry.enabled),
        source: pending.source.clone(),
        granted: union(&had, &pending.newly).within(&pending.asked),
    };
    installed.plugins.insert(pending.id.clone(), entry);
    installed
        .save(file)
        .map_err(|e| format!("Can't save plugins.json: {e}"))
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
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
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
/// own folder) and its data in `data` (`~/.hive/plugins-data`).
pub fn remove(dir: &Path, file: &Path, data: &Path, id: &str) -> Result<(), String> {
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
    let there = fs::symlink_metadata(&folder).is_ok();
    if entry.is_none() && !there {
        return Err(format!("No plugin {id}"));
    }
    if there && !dev {
        // Moved aside first: the catalog never reads it half removed.
        let leaving = hidden(dir, LEAVING);
        fs::rename(&folder, &leaving)
            .and_then(|()| fs::remove_dir_all(&leaving))
            .map_err(|e| format!("Can't remove {id}: {e}"))?;
    }
    match fs::remove_dir_all(data.join(id)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            return Err(format!("Can't remove {id}'s data: {e}"));
        }
        _ => {}
    }
    if entry.is_some() {
        installed
            .save(file)
            .map_err(|e| format!("Can't save plugins.json: {e}"))?;
    }
    Ok(())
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
    installed
        .save(file)
        .map_err(|e| format!("Can't save plugins.json: {e}"))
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
    installed
        .save(file)
        .map_err(|e| format!("Can't save plugins.json: {e}"))
}

/// The newer version tags of the plugins installed from Git (`file`), each compared with its
/// installed version (`version`, from the catalog), and why one could not be asked.
pub fn updates(
    dir: &Path,
    file: &Path,
    version: &dyn Fn(&str) -> Option<String>,
    env: &[(&str, &OsStr)],
) -> (Vec<PluginUpdate>, Vec<String>) {
    let (installed, _) = Installed::load(file);
    let (mut found, mut problems) = (Vec::new(), Vec::new());
    for (id, entry) in &installed.plugins {
        let PluginSource::Git { url, .. } = &entry.source else {
            continue;
        };
        match latest_tag(dir, url, env) {
            Ok(tag) => {
                let now = version(id).as_deref().and_then(self::version);
                if tag_version(&tag) > now {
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

//! The files of the worktree the app's files panel shows, kept current with the `notify`
//! crate (#31): inotify on Linux, FSEvents on macOS.
//!
//! What a worktree holds is what git lists: tracked files and untracked ones that are not
//! ignored, and apart from them what git ignores (14.2): ignored files, and ignored folders
//! (`node_modules`, `target`) as one entry each, whose contents are listed one level deep and
//! watched only while the app has them open. Only changes in the directories of the listed
//! files (plus empty untracked ones), in the open ignored folders and in the worktree's git
//! dir, where `HEAD` and `index` change what git reports, count; how they are watched is the
//! system's [`Strategy`] (17.6): a watch on each of those folders (inotify), or one recursive
//! watch on the worktree whose events are kept to them (FSEvents). Every relevant event (a
//! queue overflow or a rescan included) leads, after a short debounce, to a full re-list.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use notify::event::ModifyKind;
use notify::{
    Event, EventKind, PathOp, RecommendedWatcher, RecursiveMode, WatchPathConfig, Watcher as _,
};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::git;
use crate::paths::canonical;

/// Most files sent in one list.
pub const MAX_FILES: usize = 50_000;
/// Most bytes of JSON strings in one list, well inside a frame (`MAX_PAYLOAD`, 4 MiB).
pub const LIST_BUDGET: usize = 3_145_728; // 3 MiB
/// Most bytes read from one git command; the rest is cut off.
const GIT_LIMIT: u64 = 33_554_432; // 32 MiB
/// Most entries of a list made whole ([`Watcher::whole`]): what is kept of each, once and by its
/// folder, is many times its name.
const WHOLE: usize = 500_000;
/// Most directories watched in one worktree.
pub const MAX_WATCHES: usize = 8192;
/// A re-list waits until events have stopped for this long…
pub const QUIET: Duration = Duration::from_millis(200);
/// …but never longer than this after the first one, so a busy worktree still updates.
pub const MAX_DELAY: Duration = Duration::from_secs(1);

/// Events waiting to be seen; more are dropped, as a burst is already pending.
const EVENT_QUEUE: usize = 4096;
/// The most paths kept of the events since [`Watcher::touched`] was last asked; past them, every
/// file may have changed.
const MAX_TOUCHED: usize = 4096;
/// How long FSEvents gathers a burst's events into one delivery (18.28): its default, zero,
/// wakes the watcher per written file, while a re-list waits for [`QUIET`] anyway. The first
/// event after a quiet spell still comes at once (notify sets `NoDefer`).
const FSEVENT_LATENCY: Duration = Duration::from_millis(100);

/// The configuration of Hive's `notify` watchers (the files panel's and the registry's): a
/// recursive watch never walks into a link (inotify; FSEvents never does), and FSEvents
/// coalesces a burst for [`FSEVENT_LATENCY`].
pub fn watch_config() -> notify::Config {
    notify::Config::default()
        .with_follow_symlinks(false)
        .with_fsevent_latency(FSEVENT_LATENCY)
}

/// Git's list of a worktree's files, tracked or not, without the ignored ones.
const LISTED: [&str; 5] = [
    "ls-files",
    "--cached",
    "--others",
    "--exclude-standard",
    "-z",
];

/// What git lists in a worktree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listing {
    /// Sorted, `/`-separated, relative to the worktree.
    pub files: Vec<String>,
    /// What git ignores, sorted: files, and folders as `dir/`, with one level of what each
    /// open one holds (its folders as `dir/sub/`).
    pub ignored: Vec<String>,
    /// The list stopped at `MAX_FILES`, `LIST_BUDGET` or git's output limit; files and
    /// ignored entries share the caps, files first.
    pub truncated: bool,
}

/// Room left in one list: entries, and bytes of their JSON strings.
#[derive(Debug, Clone, Copy)]
struct Room {
    entries: usize,
    bytes: usize,
}

impl Room {
    /// A whole list of at most `entries` entries, for the app.
    fn full(entries: usize) -> Room {
        let bytes = LIST_BUDGET;
        Room { entries, bytes }
    }

    /// The first of `names` while they fit; true when one was left out.
    fn fill<'a>(&mut self, names: impl IntoIterator<Item = &'a str>) -> (Vec<String>, bool) {
        let mut kept = Vec::new();
        for name in names {
            let cost = serde_json::to_string(name).map_or(usize::MAX, |json| json.len());
            match (self.entries.checked_sub(1), self.bytes.checked_sub(cost)) {
                (Some(entries), Some(bytes)) => *self = Room { entries, bytes },
                _ => return (kept, true),
            }
            kept.push(name.to_owned());
        }
        (kept, false)
    }
}

/// The paths of `git ls-files -z`'s output, sorted, each once (a conflict's stages list one
/// several times), names that are not UTF-8 skipped. The last piece is dropped: empty after
/// the last NUL, or partial when the output was cut off.
fn paths(out: &[u8]) -> Vec<&str> {
    let mut pieces: Vec<&[u8]> = out.split(|&b| b == 0).collect();
    pieces.pop();
    let mut paths: Vec<&str> = pieces
        .into_iter()
        .filter_map(|p| std::str::from_utf8(p).ok())
        .collect();
    paths.sort_unstable();
    paths.dedup();
    paths
}

/// The files git lists in the worktree `root` (tracked, or not ignored) whose path is `end` or
/// ends with it, whole names compared, sorted; an error when git listed too much to know them
/// all. `plain` as for [`Watcher`]. Blocks on git.
pub fn ending(root: &Path, plain: Option<&Path>, end: &str) -> io::Result<Vec<String>> {
    ending_within(root, plain, end, GIT_LIMIT)
}

fn ending_within(
    root: &Path,
    plain: Option<&Path>,
    end: &str,
    limit: u64,
) -> io::Result<Vec<String>> {
    let (out, cut) = git(root, plain, &LISTED, limit)?;
    if cut {
        return Err(io::Error::other("too many files to look through"));
    }
    let ends = |path: &&str| {
        let before = path.strip_suffix(end);
        before.is_some_and(|before| before.is_empty() || before.ends_with('/'))
    };
    let found = paths(&out).into_iter().filter(ends);
    Ok(found.map(str::to_owned).collect())
}

/// NUL-terminated paths from `git ls-files -z` → a [`Listing`]. `cut` says git's output was
/// cut off, so its last path is partial. Names that are not UTF-8 are skipped, and so are
/// nested repositories (`dir/`); a path listed twice (a conflict's stages) is kept once.
pub fn parse(out: &[u8], cut: bool) -> Listing {
    parse_capped(out, cut, Room::full(MAX_FILES))
}

/// [`parse`] with what `room` has.
fn parse_capped(out: &[u8], cut: bool, mut room: Room) -> Listing {
    let mut files = paths(out);
    files.retain(|p| !p.ends_with('/'));
    let (files, left_out) = room.fill(files);
    Listing {
        files,
        ignored: Vec::new(),
        truncated: cut || left_out,
    }
}

/// The entries of `git ls-files --others --ignored --exclude-standard --directory -z`: files,
/// and folders as `dir/` without what they hold (git also names each file of a folder it
/// lists for holding nothing but ignored files).
pub fn parse_ignored(out: &[u8]) -> Vec<&str> {
    let mut folder: Option<&str> = None;
    let mut entries = paths(out);
    // Sorted: what a folder holds comes right after it.
    entries.retain(|entry| {
        if folder.is_some_and(|folder| entry.starts_with(folder)) {
            return false;
        }
        if entry.ends_with('/') {
            folder = Some(entry);
        }
        true
    });
    entries
}

/// What tells one folder from another: its device and inode. (Windows has none: its path is
/// checked for links again instead.)
#[cfg(unix)]
type Id = (u64, u64);

/// The folder `folder` (relative, `/`-separated) of the canonical `root`, each part of its path
/// opened from the one before with `O_NOFOLLOW`: a link in any part, swapped in at any time,
/// fails the open instead of leading out of the worktree.
#[cfg(unix)]
fn open_folder(root: &Path, folder: &str) -> Option<(std::fs::File, Id)> {
    use nix::fcntl::{AT_FDCWD, OFlag, openat};
    use nix::sys::stat::Mode;
    use std::os::unix::fs::MetadataExt;
    // `O_DIRECTORY` also keeps a FIFO from blocking the open.
    let flags = [
        OFlag::O_RDONLY,
        OFlag::O_DIRECTORY,
        OFlag::O_NOFOLLOW,
        OFlag::O_CLOEXEC,
    ];
    let flags: OFlag = flags.into_iter().collect();
    let mut fd = openat(AT_FDCWD, root, flags, Mode::empty()).ok()?;
    for part in folder.split('/') {
        // Names only: `..` would climb out.
        if matches!(part, "" | "." | "..") {
            return None;
        }
        fd = openat(&fd, part, flags, Mode::empty()).ok()?;
    }
    let file = std::fs::File::from(fd);
    let meta = file.metadata().ok()?;
    Some((file, (meta.dev(), meta.ino())))
}

/// Whether `folder` of `root` is still the folder `id` names, reached without a link.
#[cfg(unix)]
fn same(root: &Path, folder: &str, id: &Id) -> bool {
    open_folder(root, folder).is_some_and(|(_, now)| now == *id)
}

// Windows has no `openat`: its folder is checked by path, then read (`crate::windows`).
#[cfg(windows)]
use crate::windows::{folder_level as level, same_folder as same};

/// One level of the ignored folder `folder` (relative, no trailing `/`) of the canonical
/// `root`, and which folder it was: at most `most` entries, its folders as `folder/name/`,
/// names that are not UTF-8 skipped. `None` when it cannot be read, or is no longer a folder
/// of `root` itself (a link in any part of its path).
#[cfg(unix)]
fn level(root: &Path, folder: &str, most: usize) -> Option<(Vec<String>, Id)> {
    use nix::fcntl::AtFlags;
    use nix::sys::stat::{SFlag, fstatat};
    let (file, id) = open_folder(root, folder)?;
    let dir = nix::dir::Dir::from_fd(file.try_clone().ok()?.into()).ok()?;
    let entry = |entry: nix::dir::Entry| {
        let name = entry.file_name().to_str().ok()?;
        // Its own type, never its target's: a link to a folder is listed as a file, so it is
        // never opened as a folder.
        let stat = fstatat(&file, entry.file_name(), AtFlags::AT_SYMLINK_NOFOLLOW).ok()?;
        let kind = SFlag::from_bits_truncate(stat.st_mode) & SFlag::S_IFMT;
        let slash = if kind == SFlag::S_IFDIR { "/" } else { "" };
        Some(format!("{folder}/{name}{slash}"))
    };
    let entries = dir
        .into_iter()
        // Stops at the first error, as `read_dir` does: one that keeps failing (EIO) would
        // otherwise never end.
        .map_while(Result::ok)
        .filter(|entry| !matches!(entry.file_name().to_bytes(), b"." | b".."))
        .take(most)
        .filter_map(entry)
        .collect();
    Some((entries, id))
}

/// Every directory holding one of `paths`, the worktree itself (`""`) included. A path
/// ending in `/` is a directory itself.
pub fn dirs<'a>(paths: impl IntoIterator<Item = &'a str>) -> BTreeSet<&'a str> {
    let mut dirs = BTreeSet::from([""]);
    for path in paths {
        let mut rest = path;
        while let Some(end) = rest.rfind('/') {
            rest = &rest[..end];
            // Its parents are already in.
            if !dirs.insert(rest) {
                break;
            }
        }
    }
    dirs
}

/// Whether a change to `name` in the git dir changes what git reports.
pub fn git_state(name: Option<&OsStr>) -> bool {
    matches!(name.and_then(OsStr::to_str), Some("HEAD" | "index"))
}

/// When a burst of events is over: `quiet` after the last one, at most `max` after the
/// first. The clock is passed in.
#[derive(Debug, Clone, Copy)]
pub struct Debounce {
    first: Instant,
    last: Instant,
    quiet: Duration,
    max: Duration,
}

impl Debounce {
    pub fn new(now: Instant, quiet: Duration, max: Duration) -> Self {
        Self {
            first: now,
            last: now,
            quiet,
            max,
        }
    }

    pub fn event(&mut self, now: Instant) {
        self.last = now;
    }

    pub fn deadline(&self) -> Instant {
        (self.last + self.quiet).min(self.first + self.max)
    }
}

/// How a worktree's folders are watched (#31; 17.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strategy {
    /// A watch on each counted folder. An inotify watch costs no descriptor, and a recursive
    /// one would walk every ignored tree (`node_modules`, `target`) as well.
    Folders,
    /// One recursive watch on the worktree, its events kept to the counted folders. Each path
    /// an FSEvents stream watches holds a descriptor on itself and on every folder above it,
    /// so a watch per folder runs out of descriptors (~600 for 55 folders); FSEvents never
    /// walks the tree and never follows a link in it.
    Root,
}

impl Strategy {
    /// This system's: FSEvents on macOS, inotify on Linux, Windows as before (D17.0).
    pub const NATIVE: Strategy = if cfg!(target_os = "macos") {
        Strategy::Root
    } else {
        Strategy::Folders
    };
}

/// Which changes count. Shared with the watcher's thread, which drops the others before they
/// are queued, so a build or an install in an ignored tree under a [`Strategy::Root`] watch
/// never fills the queue.
#[derive(Debug, Default)]
struct Filter {
    /// Canonical, as the paths of events are.
    root: PathBuf,
    git_dir: Option<PathBuf>,
    /// A change to one of these folders (relative, `/`-separated) or to what one holds
    /// directly counts.
    dirs: BTreeSet<String>,
    /// Untracked folders, of which git names only the top: a change anywhere under one counts.
    trees: BTreeSet<String>,
    /// The filesystem may name a folder otherwise than git lists it (APFS, macOS's default:
    /// case-insensitive, and an NFD name is the NFC one git lists): `dirs` and `trees` are kept
    /// in ASCII lowercase ([`Filter::key`]), and a name that is not ASCII always counts.
    folded: bool,
    /// Every change in the worktree counts: nothing is listed yet ([`Watcher::whole`]).
    every: bool,
    /// An event that counts did not fit in the queue since [`Watcher::touched`] was last asked.
    dropped: bool,
}

/// `name` as names are compared: in ASCII lowercase when `folded` ([`Filter`]).
pub fn key(name: &str, folded: bool) -> String {
    if folded {
        name.to_ascii_lowercase()
    } else {
        name.to_owned()
    }
}

/// Whether this system's file names may differ from git's ([`Filter`]'s `folded`).
pub const FOLDED: bool = cfg!(target_os = "macos");

/// What the events of a worktree named since [`Watcher::touched`] was last asked (38.21b2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Touched {
    /// Files and folders (relative, `/`-separated) that may have changed, come or gone.
    pub paths: BTreeSet<String>,
    /// `HEAD` or `index` changed: what is listed may have.
    pub git: bool,
    /// Events were lost, or too many: any file may have changed.
    pub any: bool,
}

impl Filter {
    /// How `name` (relative, `/`-separated) is compared: ASCII lowercase when `folded`.
    fn key(&self, name: &str) -> String {
        key(name, self.folded)
    }

    /// Whether `event` may change what git lists. A watcher error, an event without a path (an
    /// overflow) and a rescan (FSEvents' `MustScanSubDirs`: events were dropped, or coalesced
    /// into a folder) may stand for lost changes: a full re-list is safe.
    fn wants(&self, event: &notify::Result<Event>) -> bool {
        let Ok(event) = event else { return true };
        event.need_rescan()
            || event.paths.is_empty()
            || event.paths.iter().any(|path| self.counts(path))
    }

    /// Whether a change to `path` counts: in the git dir, only `HEAD` and `index` do; in the
    /// worktree, a counted folder, what one holds, and anything under an untracked folder.
    fn counts(&self, path: &Path) -> bool {
        let git_dir = self.git_dir.as_ref();
        if let Some(git_dir) = git_dir.filter(|git_dir| path.starts_with(git_dir)) {
            return path.parent() == Some(git_dir) && git_state(path.file_name());
        }
        let Some(rel) = self.relative(path) else {
            return false;
        };
        // Its normalization may not be git's: a re-list is safe.
        if self.every || (self.folded && !rel.is_ascii()) {
            return true;
        }
        let rel = self.key(&rel);
        let parent = rel.rfind('/').map_or("", |end| &rel[..end]);
        if self.dirs.contains(&rel) || self.dirs.contains(parent) {
            return true;
        }
        // One step up per `/`: bounded by the path.
        let mut rest = rel.as_str();
        while let Some(end) = rest.rfind('/') {
            rest = &rest[..end];
            if self.trees.contains(rest) {
                return true;
            }
        }
        false
    }

    /// `path` in the worktree, with git's `/` (Windows: `\`); `None` outside it.
    fn relative(&self, path: &Path) -> Option<String> {
        let rel = path.strip_prefix(&self.root).ok().and_then(Path::to_str);
        rel.map(|rel| rel.replace(MAIN_SEPARATOR, "/"))
    }

    /// Adds what `event`, one that [`Filter::wants`], names to `touched`.
    fn touch(&self, event: &notify::Result<Event>, touched: &mut Touched) {
        let paths: &[PathBuf] = match event {
            Ok(event) if !event.need_rescan() => &event.paths,
            _ => &[],
        };
        touched.any |= paths.is_empty();
        for path in paths.iter().filter(|path| self.counts(path)) {
            let in_git = |dir: &PathBuf| path.starts_with(dir);
            let rel = self.relative(path);
            match rel.filter(|_| !self.git_dir.as_ref().is_some_and(in_git)) {
                None => touched.git = true,
                // Its normalization may not be git's.
                Some(rel) if self.folded && !rel.is_ascii() => touched.any = true,
                Some(rel) => drop(touched.paths.insert(rel)),
            }
        }
        touched.any |= touched.paths.len() > MAX_TOUCHED;
        if touched.any {
            touched.paths.clear();
        }
    }
}

/// Queues `event` for [`Watcher::changed`] when it may count; runs on the watcher's thread.
fn forward(
    event: notify::Result<Event>,
    filter: &Mutex<Filter>,
    tx: &mpsc::Sender<notify::Result<Event>>,
) {
    // Git reads the worktree on every re-list: reads never count.
    let read = matches!(&event, Ok(event) if event.kind.is_access());
    if !read && !folders_own(&event) && lock(filter).wants(&event) {
        // Full: a burst is already waiting to be seen.
        if tx.try_send(event).is_err() {
            lock(filter).dropped = true;
        }
    }
}

/// Whether `event` is only folders' own change, which changes nothing git lists: what a folder
/// holds has its own watch, or is ignored. (Windows reports one for a write anywhere under it,
/// Unix for its mode.) Each path is looked at here, on the watcher's thread, never on the
/// service's runtime (R32.2.20).
fn folders_own(event: &notify::Result<Event>) -> bool {
    let Ok(event) = event else { return false };
    let itself = matches!(
        event.kind,
        EventKind::Modify(ModifyKind::Any | ModifyKind::Metadata(_))
    );
    // Never through a link: one to a network path would reach its host.
    let folder = |path: &PathBuf| path.symlink_metadata().is_ok_and(|meta| meta.is_dir());
    itself && event.paths.iter().all(folder)
}

/// The filter, whoever panicked holding it: it is only ever replaced whole.
fn lock(filter: &Mutex<Filter>) -> MutexGuard<'_, Filter> {
    filter.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Watches one worktree.
pub struct Watcher {
    /// Canonical, as the paths of events are.
    root: PathBuf,
    watcher: RecommendedWatcher,
    events: mpsc::Receiver<notify::Result<Event>>,
    git_dir: Option<PathBuf>,
    /// The empty repository a folder project's folder (23.1) is listed with
    /// ([`git::command_in`]); `None` for a worktree.
    plain: Option<PathBuf>,
    strategy: Strategy,
    /// What counts, shared with the watcher's thread.
    filter: Arc<Mutex<Filter>>,
    /// Watched directories, relative to `root`.
    dirs: BTreeSet<String>,
    /// Those with a watch of their own: every one with [`Strategy::Folders`], the open ignored
    /// folders with [`Strategy::Root`].
    own: BTreeSet<String>,
    /// The ignored folders the app opened, relative to `root`.
    open: BTreeSet<String>,
    /// What the events seen named, once [`Watcher::touched`] was asked.
    touched: Option<Touched>,
    /// Called with each open ignored folder right before it is read and right before it is
    /// watched: tests swap the folder there.
    hook: fn(Step, &Path, &str),
    /// What one list holds at most: what the app is sent (tests lower it, so a full list stays
    /// small), unless [`Watcher::whole`].
    most: Room,
    /// Whether the last list began to watch a folder of its own.
    began: bool,
    /// Most folders that count: `MAX_WATCHES`.
    max_folders: usize,
}

/// Where [`Watcher::list`] is with an open ignored folder when it calls its hook.
#[derive(Debug, Clone, Copy)]
enum Step {
    Read,
    Watch,
}

impl Watcher {
    /// Starts watching the worktree at `root`'s git dir; [`Watcher::list`] adds the rest.
    /// Blocks on git; must run inside the tokio runtime.
    pub fn new(root: &Path) -> io::Result<Self> {
        Self::with(root, Strategy::NATIVE, None)
    }

    /// [`Watcher::new`] for the folder `root` of a folder project (23.1), in no repository:
    /// listed as the work tree of the empty repository `plain`, with no git dir to watch.
    pub fn plain(root: &Path, plain: &Path) -> io::Result<Self> {
        Self::with(root, Strategy::NATIVE, Some(plain))
    }

    /// [`Watcher::new`] with `strategy`; with [`Strategy::Root`] the worktree is watched
    /// at once.
    fn with(root: &Path, strategy: Strategy, plain: Option<&Path>) -> io::Result<Self> {
        let out = match plain {
            None => git(root, None, &["rev-parse", "--absolute-git-dir"], 65_536)?.0,
            Some(_) => Vec::new(),
        };
        let root = canonical(root)?;
        let filter = Arc::new(Mutex::new(Filter {
            root: root.clone(),
            git_dir: None,
            dirs: BTreeSet::new(),
            trees: BTreeSet::new(),
            folded: FOLDED,
            every: false,
            dropped: false,
        }));
        let (tx, events) = mpsc::channel(EVENT_QUEUE);
        let shared = filter.clone();
        let handler = move |event| forward(event, &shared, &tx);
        let mut watcher =
            RecommendedWatcher::new(handler, watch_config()).map_err(io::Error::other)?;
        let git_dir = PathBuf::from(String::from_utf8_lossy(&out).trim_end());
        let git_dir = (plain.is_none())
            .then(|| canonical(&git_dir).ok())
            .flatten()
            .filter(|dir| watcher.watch(dir, RecursiveMode::NonRecursive).is_ok());
        if strategy == Strategy::Root {
            let root = root.as_path();
            watcher
                .watch(root, RecursiveMode::Recursive)
                .map_err(io::Error::other)?;
        }
        Ok(Self {
            root,
            watcher,
            events,
            git_dir,
            plain: plain.map(Path::to_path_buf),
            strategy,
            filter,
            dirs: BTreeSet::new(),
            own: BTreeSet::new(),
            open: BTreeSet::new(),
            touched: None,
            hook: |_, _, _| {},
            most: Room::full(MAX_FILES),
            began: false,
            max_folders: MAX_WATCHES,
        })
    }

    /// Lists every file git names, past what the app is sent, for whoever compares two lists
    /// (38.21b2): git's output is bounded still, the files and folders at [`WHOLE`], and, where each
    /// folder is a watch of its own, the folders. Until the first list every change in the worktree
    /// counts.
    pub fn whole(&mut self) {
        // The names' bytes are git's output's.
        let bytes = usize::MAX;
        self.most = Room {
            entries: WHOLE,
            bytes,
        };
        self.max_folders = match self.strategy {
            Strategy::Root => WHOLE,
            Strategy::Folders => MAX_WATCHES,
        };
        lock(&self.filter).every = true;
    }

    /// The ignored folders the app has open (`/`-separated, relative, no trailing `/`), at
    /// most `MAX_WATCHES`. [`Watcher::list`] lists and watches one only while it is an ignored
    /// folder that listing holds, so a folder inside one counts only while that one is open.
    pub fn open(&mut self, folders: impl IntoIterator<Item = String>) {
        self.open = folders.into_iter().take(MAX_WATCHES).collect();
    }

    /// The worktree, resolved.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// What the events named since this was last asked; kept from the first time on (the files
    /// panel, which lists everything again, never asks).
    pub fn touched(&mut self) -> Touched {
        let mut touched = self.touched.replace(Touched::default()).unwrap_or_default();
        if std::mem::take(&mut lock(&self.filter).dropped) {
            touched.any = true;
        }
        touched
    }

    /// [`Watcher::list`], made again (twice at most) while the last one began to watch a folder of
    /// its own (inotify): what came to it between the two is in no list and no event.
    pub fn settled(&mut self) -> io::Result<Listing> {
        let mut lists = 0;
        loop {
            let listing = self.list()?;
            lists += 1;
            if lists == 3 || !self.began {
                return Ok(listing);
            }
        }
    }

    /// Lists the worktree and moves the watches to the directories it lists. Blocks on git.
    pub fn list(&mut self) -> io::Result<Listing> {
        let (out, cut) = git(&self.root, self.plain.as_deref(), &LISTED, GIT_LIMIT)?;
        let mut listing = parse_capped(&out, cut, self.most);
        let ls = [
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
            "-z",
        ];
        let (out, cut) = git(&self.root, self.plain.as_deref(), &ls, GIT_LIMIT)?;
        let mut ignored: BTreeSet<String> =
            parse_ignored(&out).into_iter().map(str::to_owned).collect();
        // Parents first: a folder inside an open one is there once that one was listed.
        let mut opened = Vec::new();
        for folder in &self.open {
            // Enough to fill the list: whatever comes next would be left out.
            if listing.files.len() + ignored.len() > self.most.entries {
                break;
            }
            if !ignored.contains(&format!("{folder}/")) {
                continue;
            }
            // One more than fits, so a cut list says so; never more, however big the folder.
            // Git names a folder only when it tracks nothing in it, so nothing here is listed.
            // Not read, not watched either: the watch would follow the same path.
            (self.hook)(Step::Read, &self.root, folder);
            let Some((level, id)) = level(&self.root, folder, self.most.entries + 1) else {
                continue;
            };
            ignored.extend(level);
            opened.push((folder.as_str(), id));
        }
        let mut room = self.most;
        room.fill(listing.files.iter().map(String::as_str));
        let (kept, left_out) = room.fill(ignored.iter().map(String::as_str));
        listing.ignored = kept;
        listing.truncated |= cut || left_out;
        // Untracked directories too, even empty ones, so files created in them are seen. Git
        // names only the top of a new untracked tree: under a `Root` watch a change anywhere
        // below it counts; with `Folders` (inotify), `mkdir -p a/b` watches `a` alone until a
        // file appears.
        let ls = [
            "ls-files",
            "--others",
            "--exclude-standard",
            "--directory",
            "-z",
        ];
        let (untracked, _) = git(&self.root, self.plain.as_deref(), &ls, GIT_LIMIT)?;
        let untracked: Vec<&str> = parse_dirs(&untracked).take(self.max_folders).collect();
        let files = listing.files.iter().map(String::as_str);
        let mut wanted = dirs(files.chain(untracked.iter().copied()));
        wanted.extend(opened.iter().map(|(folder, _)| *folder));
        let wanted: BTreeSet<&str> = wanted.into_iter().take(self.max_folders).collect();
        // Counted from now on, before any watch moves, so no change in a new folder is lost.
        {
            let mut filter = lock(&self.filter);
            filter.every = false;
            filter.git_dir.clone_from(&self.git_dir);
            filter.dirs = wanted.iter().map(|dir| filter.key(dir)).collect();
            let trees = untracked.iter().filter_map(|dir| dir.strip_suffix('/'));
            filter.trees = trees.map(|dir| filter.key(dir)).collect();
        }
        // The folders that need a watch of their own. Under the worktree's recursive watch only
        // the open ignored ones get one, which it covers (FSEvents adds no path to its
        // stream, so no descriptor), so they go through the checks below (15.2) either way.
        let own: BTreeSet<&str> = match self.strategy {
            Strategy::Folders => wanted.clone(),
            Strategy::Root => opened
                .iter()
                .map(|(folder, _)| *folder)
                .filter(|folder| wanted.contains(folder))
                .collect(),
        };
        // Removed first: a renamed directory keeps its watch, which must not be reused.
        let gone = self.own.iter().filter(|dir| !own.contains(dir.as_str()));
        // Unwatching fails when the directory is gone, which removed its watch already.
        let unwatch = gone.map(|dir| PathOp::unwatch(self.root.join(dir)));
        let added: Vec<&str> = own
            .iter()
            .copied()
            .filter(|dir| !self.own.contains(*dir))
            .collect();
        self.began = !added.is_empty();
        // A link at the end of the path is watched as itself, never followed (inotify).
        let config = WatchPathConfig::new(RecursiveMode::NonRecursive);
        let config = config.with_dereference_symlinks(false);
        let watch = added
            .iter()
            .map(|dir| PathOp::Watch(self.root.join(dir), config.clone()));
        let ops = unwatch.chain(watch).collect();
        let keys = |watcher: &RecommendedWatcher| -> io::Result<BTreeSet<PathBuf>> {
            let paths = watcher.watched_paths().map_err(io::Error::other)?;
            Ok(paths.into_iter().map(|watched| watched.path).collect())
        };
        // Only an open folder watched anew is checked below.
        let fresh = opened.iter().any(|(folder, _)| !self.own.contains(*folder));
        let before = if fresh {
            keys(&self.watcher)?
        } else {
            BTreeSet::new()
        };
        for (folder, _) in &opened {
            (self.hook)(Step::Watch, &self.root, folder);
        }
        let watcher = &mut self.watcher;
        let mut failed = update(|ops| watcher.update_paths(ops).map_err(Box::new), ops)
            .map_err(io::Error::other)?;
        // A watch takes a path, never a descriptor (inotify, FSEvents and Windows alike), so it
        // may follow a link swapped in after the read: an open folder that is no longer the one
        // read loses its new watch again. One swapped out and back between the watch and this
        // check keeps it, on a folder whose events only ever ask for a re-list.
        let swapped: Vec<PathBuf> = opened
            .iter()
            .filter(|(folder, id)| !self.own.contains(*folder) && !same(&self.root, folder, id))
            .map(|(folder, _)| self.root.join(folder))
            .collect();
        if !swapped.is_empty() {
            // Dropped by the key the watcher keeps: inotify keeps the path given, FSEvents what
            // it resolved to, which the path may no longer lead to. Every new watch but those
            // of the folders kept goes.
            let kept: BTreeSet<PathBuf> = added
                .iter()
                .map(|dir| self.root.join(dir))
                .filter(|path| !swapped.contains(path))
                .collect();
            let stray = keys(watcher)?
                .into_iter()
                .filter(|key| !before.contains(key) && !kept.contains(key))
                .map(PathOp::unwatch)
                .collect();
            update(|ops| watcher.update_paths(ops).map_err(Box::new), stray)
                .map_err(io::Error::other)?;
            failed.extend(swapped);
        }
        self.own.retain(|dir| own.contains(dir.as_str()));
        let watched = added
            .into_iter()
            .filter(|dir| !failed.contains(&self.root.join(dir)));
        self.own.extend(watched.map(str::to_owned));
        // A folder that needed a watch of its own counts only once it has one.
        let counted = wanted
            .into_iter()
            .filter(|dir| !own.contains(dir) || self.own.contains(*dir));
        self.dirs = counted.map(str::to_owned).collect();
        // Nor does an open folder whose watch failed or was swapped (15.2) count any longer.
        let mut filter = lock(&self.filter);
        filter.dirs = self.dirs.iter().map(|dir| filter.key(dir)).collect();
        drop(filter);
        Ok(listing)
    }

    /// Waits until something in the worktree changed and the burst of events is over.
    pub async fn changed(&mut self) -> io::Result<()> {
        // Every wait is in this one loop, so no helper can return without waiting.
        let mut burst: Option<Debounce> = None;
        loop {
            let deadline = burst.map(|burst| burst.deadline());
            let settled = tokio::time::sleep_until(deadline.unwrap_or_else(Instant::now));
            tokio::select! {
                event = self.events.recv() => {
                    // No event ever again: the watcher's thread is gone.
                    let event = event.ok_or(io::ErrorKind::BrokenPipe)?;
                    if self.saw(event) {
                        let now = Instant::now();
                        let debounce = Debounce::new(now, QUIET, MAX_DELAY);
                        burst.get_or_insert(debounce).event(now);
                    }
                }
                () = settled, if deadline.is_some() => return Ok(()),
            }
        }
    }

    /// Whether `event` may change what git lists.
    fn saw(&mut self, event: notify::Result<Event>) -> bool {
        if let Ok(event) = &event
            && matches!(
                event.kind,
                EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_))
            )
        {
            // A directory gone or moved lost its watch. Kept with git's `/` (Windows: `\`).
            for path in &event.paths {
                let dir = path.strip_prefix(&self.root).ok().and_then(Path::to_str);
                if let Some(dir) = dir.map(|dir| dir.replace(MAIN_SEPARATOR, "/")) {
                    self.dirs.remove(&dir);
                    self.own.remove(&dir);
                }
            }
        }
        // A folder's own change was dropped before it was queued ([`folders_own`]).
        let filter = lock(&self.filter);
        let wants = filter.wants(&event);
        if let Some(touched) = self.touched.as_mut().filter(|_| wants) {
            filter.touch(&event, touched);
        }
        wants
    }
}

/// Applies `ops` in one batch with `apply` (a watcher's `update_paths`: FSEvents restarts its
/// stream once a batch, an empty one too, so none is applied), going on past the ones that
/// fail: the paths of those. An error when the watcher itself failed.
pub fn update(
    mut apply: impl FnMut(Vec<PathOp>) -> Result<(), Box<notify::UpdatePathsError>>,
    mut ops: Vec<PathOp>,
) -> notify::Result<Vec<PathBuf>> {
    let mut failed = Vec::new();
    // Each round leaves out the op that failed: at most one round per op.
    while !ops.is_empty() {
        let Err(err) = apply(ops).map_err(|err| *err) else {
            break;
        };
        let origin = err.origin.ok_or(err.source)?;
        failed.push(origin.into_path());
        ops = err.remaining;
    }
    Ok(failed)
}

/// The directories among `--directory` entries (`dir/`), not UTF-8 ones skipped.
fn parse_dirs(out: &[u8]) -> impl Iterator<Item = &str> {
    out.split(|&b| b == 0)
        .filter_map(|p| std::str::from_utf8(p).ok())
        .filter(|p| p.ends_with('/'))
}

/// `git -C <root> <args>`'s output (in no repository with `plain`, [`git::command_in`]), at
/// most `limit` bytes, within [`git::TIME_LIMIT`]; true when it was cut off there (git is
/// then stopped).
fn git(
    root: &Path,
    plain: Option<&Path>,
    args: &[&str],
    limit: u64,
) -> io::Result<(Vec<u8>, bool)> {
    let mut command = git::command_in(root, plain)?;
    let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    command.args(&args);
    let keep = git::Stdout::Cut(limit);
    let ran = git::ran(command, "git", &args, &[], keep, git::TIME_LIMIT)?;
    let ran = git::checked(ran, "git", &args, &[0], keep)?;
    Ok((ran.out, ran.cut))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn watchers_coalesce_bursts_and_never_follow_links() {
        let config = watch_config();
        assert_eq!(config.fsevent_latency(), Duration::from_millis(100));
        assert!(!config.follow_symlinks());
    }

    fn names(listing: &Listing) -> Vec<&str> {
        listing.files.iter().map(String::as_str).collect()
    }

    #[test]
    fn files_are_found_by_the_end_of_their_path_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        crate::git::output(dir.path(), &["init", "-q"], &[0]).unwrap();
        std::fs::create_dir(dir.path().join("a")).unwrap();
        for path in ["b.rs", "a/b.rs", "a/bb.rs"] {
            std::fs::write(dir.path().join(path), "").unwrap();
        }
        let ending = |end: &str, limit| ending_within(dir.path(), None, end, limit);
        assert_eq!(ending("b.rs", 100).unwrap(), ["a/b.rs", "b.rs"]);
        assert_eq!(ending("a/b.rs", 100).unwrap(), ["a/b.rs"]);
        assert!(ending("c.rs", 100).unwrap().is_empty());
        let cut = ending("a/b.rs", 10).unwrap_err();
        assert_eq!(cut.to_string(), "too many files to look through");
    }

    #[test]
    fn listings_are_sorted_deduplicated_and_skip_bad_names() {
        let out = b"b.txt\0a/z.rs\0a/z.rs\0bad\xff\0nested/\0a b\0";
        let listing = parse(out, false);
        assert_eq!(names(&listing), ["a b", "a/z.rs", "b.txt"]);
        assert!(!listing.truncated);
        assert_eq!(parse(b"", false), Listing::default());
    }

    #[test]
    fn a_cut_listing_drops_its_partial_last_path() {
        let listing = parse(b"a\0b\0par", true);
        assert_eq!(names(&listing), ["a", "b"]);
        assert!(listing.truncated);
    }

    #[test]
    fn listings_stop_at_the_file_cap() {
        let out: Vec<u8> = (0..=MAX_FILES)
            .flat_map(|i| format!("f{i:06}\0").into_bytes())
            .collect();
        let listing = parse(&out, false);
        assert_eq!(listing.files.len(), MAX_FILES);
        assert_eq!(
            listing.files.last().unwrap(),
            &format!("f{:06}", MAX_FILES - 1)
        );
        assert!(listing.truncated);
        let exact = parse(&out[..out.len() - 8], false);
        assert_eq!(exact.files.len(), MAX_FILES);
        assert!(!exact.truncated);
    }

    #[test]
    fn listings_stop_at_the_byte_budget() {
        // Each name costs 1000 bytes of JSON: 998 characters and two quotes.
        let out: Vec<u8> = (0..4000)
            .flat_map(|i| format!("{i:04}{}\0", "x".repeat(994)).into_bytes())
            .collect();
        let listing = parse(&out, false);
        assert_eq!(listing.files.len(), LIST_BUDGET / 1000);
        assert!(listing.truncated);
        // Escapes count: a quote costs two bytes.
        let quoted = format!("{}\0", "\"".repeat(LIST_BUDGET / 2 - 1));
        assert_eq!(parse(quoted.as_bytes(), false).files.len(), 1);
        let over = format!("{}\0", "\"".repeat(LIST_BUDGET / 2));
        assert!(parse(over.as_bytes(), false).files.is_empty());
    }

    #[test]
    fn ignored_folders_are_listed_without_what_they_hold() {
        // As git lists a folder holding only ignored files: the folder, then each file.
        let out = b"logs/b.log\0.env\0logs/\0logs/a.log\0src/x.o\0logs-old.txt\0bad\xff\0par";
        assert_eq!(
            parse_ignored(out),
            [".env", "logs-old.txt", "logs/", "src/x.o"]
        );
        assert!(parse_ignored(b"").is_empty());
    }

    #[test]
    fn a_level_of_an_ignored_folder_never_goes_through_a_link() {
        let dir = tempfile::tempdir().unwrap();
        let root = &canonical(dir.path()).unwrap();
        write(root, "deps/a/x.js");
        write(root, "deps/b.js");
        let names = |folder| level(root, folder, 10).map(|(names, _)| names);
        let (mut got, id) = level(root, "deps", 10).unwrap();
        got.sort();
        assert_eq!(got, ["deps/a/", "deps/b.js"]);
        assert!(same(root, "deps", &id));
        // Windows checks the path only.
        #[cfg(unix)]
        assert!(!same(root, "deps/a", &id));
        assert_eq!(level(root, "deps", 1).unwrap().0.len(), 1);
        assert_eq!(names("deps/a"), Some(vec!["deps/a/x.js".to_owned()]));
        assert_eq!(names("gone"), None);
        assert_eq!(names("deps/b.js"), None);
        #[cfg(unix)]
        {
            // Names only, never a step up or an empty part.
            assert_eq!(names("deps/.."), None);
            assert_eq!(names("deps/a/.."), None);
            assert_eq!(names("deps/."), None);
            assert_eq!(names("deps//a"), None);
            std::os::unix::fs::symlink(root.join("deps"), root.join("link")).unwrap();
            std::os::unix::fs::symlink(root.join("deps"), root.join("deps/c")).unwrap();
            assert_eq!(names("link"), None);
            // Nor through a link in the middle of the path.
            assert_eq!(names("link/a"), None);
            // A link to a folder inside one is listed as a file, so it is never opened.
            assert!(names("deps").unwrap().contains(&"deps/c".to_owned()));
        }
    }

    /// Moves `folder` of `root` out of the worktree, next to it, and puts a link to it there.
    #[cfg(unix)]
    fn swap(root: &Path, folder: &str) {
        let dir = root.join(folder);
        let outside = root.with_file_name("outside");
        std::fs::rename(&dir, &outside).unwrap();
        std::os::unix::fs::symlink(&outside, &dir).unwrap();
    }

    /// Takes the link back out and the folder back in.
    #[cfg(unix)]
    fn unswap(root: &Path, folder: &str) {
        let dir = root.join(folder);
        std::fs::remove_file(&dir).unwrap();
        std::fs::rename(root.with_file_name("outside"), &dir).unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_folder_swapped_for_a_link_out_of_the_worktree_is_neither_listed_nor_watched() {
        let dir = tempfile::tempdir().unwrap();
        let root = canonical(dir.path()).unwrap().join("repo");
        std::fs::create_dir(&root).unwrap();
        run_git(&root, &["init", "-q"]);
        std::fs::write(root.join(".gitignore"), "deps/\n").unwrap();
        write(&root, "deps/x.js");
        write(&root, "deps/a/z.js");
        let mut watcher = Watcher::new(&root).unwrap();
        watcher.open(["deps".to_owned(), "deps/a".to_owned()]);
        // What the watcher itself watches: FSEvents keeps what a path resolved to.
        let keys = |watcher: &Watcher| {
            let paths = watcher.watcher.watched_paths().unwrap();
            paths
                .into_iter()
                .map(|watched| watched.path)
                .collect::<BTreeSet<_>>()
        };

        // Swapped after git named it an ignored folder, right before it is read (the only
        // folder read, and none is watched yet).
        watcher.hook = |_, root, folder| swap(root, folder);
        let listing = watcher.list().unwrap();
        assert_eq!(listing.ignored, ["deps/"]);
        assert_eq!(watched(&watcher), [""]);
        let base = keys(&watcher);
        assert_eq!(base.len(), 2, "the worktree and its git dir: {base:?}");
        assert!(base.iter().all(|key| key.starts_with(&root)), "{base:?}");
        unswap(&root, "deps");

        // Swapped after it was read, right before it is watched: read from the worktree, but
        // the watches made through the link, at the end of the path or in its middle, go.
        watcher.hook = |step, root, folder| {
            if matches!(step, Step::Watch) && folder == "deps" {
                swap(root, folder);
            }
        };
        let listing = watcher.list().unwrap();
        let read = ["deps/", "deps/a/", "deps/a/z.js", "deps/x.js"];
        assert_eq!(listing.ignored, read);
        assert_eq!(watched(&watcher), [""]);
        assert_eq!(keys(&watcher), base);
        // A write out there is not seen.
        changes(&mut watcher, NEVER).await;
        let outside = root.with_file_name("outside");
        std::fs::write(outside.join("y.js"), "").unwrap();
        std::fs::write(outside.join("a/w.js"), "").unwrap();
        // Only the link swapped in may still come in (`changes_but`).
        let link = [root.join("deps")];
        assert_eq!(changes_but(&mut watcher, NEVER, &link).await, None);
        unswap(&root, "deps");

        // Left alone, it is read and watched.
        watcher.hook = |_, _, _| {};
        let listing = watcher.list().unwrap();
        let read = [
            "deps/",
            "deps/a/",
            "deps/a/w.js",
            "deps/a/z.js",
            "deps/x.js",
            "deps/y.js",
        ];
        assert_eq!(listing.ignored, read);
        assert_eq!(watched(&watcher), ["", "deps", "deps/a"]);
        let mut all = base.clone();
        all.extend([root.join("deps"), root.join("deps/a")]);
        assert_eq!(keys(&watcher), all);
    }

    // The watches made through a link always come and go here: the folder swapped is inside
    // one no watch held yet, so no event of the swap reaches the watcher. (Swapped in a watched
    // folder, inotify's thread may read the swap's event only after the new watches are made,
    // and drop them all itself before they are checked.)
    #[cfg(unix)]
    #[tokio::test]
    async fn a_folder_swapped_inside_one_not_yet_watched_loses_every_watch_made_through_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = canonical(dir.path()).unwrap().join("repo");
        std::fs::create_dir(&root).unwrap();
        run_git(&root, &["init", "-q"]);
        std::fs::write(root.join(".gitignore"), "deps/\n").unwrap();
        write(&root, "deps/x.js");
        write(&root, "deps/a/z.js");
        write(&root, "deps/a/b/w.js");
        let mut watcher = Watcher::new(&root).unwrap();
        let open = ["deps", "deps/a", "deps/a/b"];
        watcher.open(open.map(str::to_owned));
        // Read from the worktree, swapped right before it is watched.
        watcher.hook = |step, root, folder| {
            if matches!(step, Step::Watch) && folder == "deps/a" {
                swap(root, folder);
            }
        };
        let listing = watcher.list().unwrap();
        let read = [
            "deps/",
            "deps/a/",
            "deps/a/b/",
            "deps/a/b/w.js",
            "deps/a/z.js",
            "deps/x.js",
        ];
        assert_eq!(listing.ignored, read);
        // The folder it is in keeps its watch; the link and the folder past it have none.
        assert_eq!(watched(&watcher), ["", "deps"]);
        let paths = watcher.watcher.watched_paths().unwrap();
        let keys: BTreeSet<PathBuf> = paths.into_iter().map(|watched| watched.path).collect();
        let want = [root.clone(), root.join(".git"), root.join("deps")];
        assert_eq!(keys, BTreeSet::from(want));
    }

    #[test]
    fn every_directory_of_the_listed_paths_is_watched() {
        let got = dirs(["a/b/c.rs", "a/d.rs", "top.rs", "new/", "x/y/"]);
        let want = BTreeSet::from(["", "a", "a/b", "new", "x", "x/y"]);
        assert_eq!(got, want);
        assert_eq!(dirs([]), BTreeSet::from([""]));
    }

    #[test]
    fn only_untracked_directories_are_taken_from_the_directory_listing() {
        let got: Vec<&str> = parse_dirs(b"a.txt\0new/\0bad\xff/\0").collect();
        assert_eq!(got, ["new/"]);
    }

    #[test]
    fn only_head_and_index_matter_in_the_git_dir() {
        assert!(git_state(Some(OsStr::new("HEAD"))));
        assert!(git_state(Some(OsStr::new("index"))));
        assert!(!git_state(Some(OsStr::new("index.lock"))));
        assert!(!git_state(Some(OsStr::new("FETCH_HEAD"))));
        assert!(!git_state(None));
    }

    #[test]
    fn a_burst_settles_after_a_quiet_spell_or_the_longest_delay() {
        let start = Instant::now();
        let mut debounce = Debounce::new(start, QUIET, MAX_DELAY);
        assert_eq!(debounce.deadline(), start + QUIET);
        debounce.event(start + QUIET / 2);
        assert_eq!(debounce.deadline(), start + QUIET / 2 + QUIET);
        // Events keep coming: the first one bounds the wait.
        debounce.event(start + MAX_DELAY);
        assert_eq!(debounce.deadline(), start + MAX_DELAY);
    }

    #[test]
    fn git_output_is_cut_at_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let (full, cut) = git(dir.path(), None, &["--version"], 1024).unwrap();
        assert!(full.starts_with(b"git version "), "{full:?}");
        assert!(!cut);
        assert_eq!(
            git(dir.path(), None, &["--version"], 4).unwrap(),
            (b"git ".to_vec(), true)
        );
        let exact = full.len() as u64;
        assert_eq!(
            git(dir.path(), None, &["--version"], exact).unwrap(),
            (full, false)
        );
        // An argument git cannot be given runs nothing.
        let err = git(dir.path(), None, &["a\0b"], 1024).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn watches_that_fail_are_named_and_the_others_still_made() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name);
        std::fs::create_dir(path("a")).unwrap();
        std::fs::create_dir(path("b")).unwrap();
        // A channel, not a closure: no event comes, and coverage counts a closure never run.
        let (events, _) = std::sync::mpsc::channel();
        let mut watcher = notify::recommended_watcher(events).unwrap();
        let names = ["x", "a", "y", "b"];
        let ops = names.map(|name| PathOp::watch_non_recursive(path(name)));
        let failed = update(
            |ops| watcher.update_paths(ops).map_err(Box::new),
            ops.into(),
        )
        .unwrap();
        assert_eq!(failed, [path("x"), path("y")]);
        let mut watched: Vec<PathBuf> = watcher
            .watched_paths()
            .unwrap()
            .into_iter()
            .map(|watched| watched.path)
            .collect();
        watched.sort();
        assert_eq!(watched, [path("a"), path("b")]);
    }

    #[test]
    fn a_watcher_that_fails_itself_is_an_error() {
        let broken = |_| {
            Err(Box::new(notify::UpdatePathsError::new(
                notify::Error::generic("no stream"),
                None,
                Vec::new(),
            )))
        };
        let ops = vec![PathOp::watch_non_recursive("a")];
        let err = update(broken, ops).unwrap_err();
        assert!(matches!(err.kind, notify::ErrorKind::Generic(why) if why == "no stream"));
    }

    /// A new repository in a temporary directory; the tests' own git never reads the user's config.
    fn repo() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = canonical(dir.path()).unwrap();
        run_git(&root, &["init", "-q"]);
        (dir, root)
    }

    fn run_git(root: &Path, args: &[&str]) {
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }

    fn write(root: &Path, rel: &str) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, rel).unwrap();
    }

    fn watched(watcher: &Watcher) -> Vec<&str> {
        watcher.dirs.iter().map(String::as_str).collect()
    }

    /// Whether the watcher reports a change within `wait`.
    async fn changes(watcher: &mut Watcher, wait: Duration) -> bool {
        tokio::time::timeout(wait, watcher.changed()).await.is_ok()
    }

    /// The first event counted within `wait` that is about anything but `echoes`. FSEvents
    /// reports a path that changed a moment ago with all it went through (made, renamed,
    /// its `com.apple.provenance` set), in one batch or in several, a later one long after on
    /// a loaded machine: an earlier step's paths may still come, and no quiet spell rules
    /// them out. Each event until the first that counts is seen, as [`Watcher::changed`] would.
    async fn changes_but(
        watcher: &mut Watcher,
        wait: Duration,
        echoes: &[PathBuf],
    ) -> Option<String> {
        let fresh = async {
            let mut fresh = false;
            let mut said = String::new();
            while !fresh {
                let event = watcher.events.recv().await;
                let echo = matches!(&event, Some(Ok(event)) if !event.paths.is_empty()
                    && event.paths.iter().all(|path| echoes.contains(path)));
                said = format!("{event:?}");
                // A closed queue counts too: the watcher is gone.
                fresh = !echo & event.is_none_or(|event| watcher.saw(event));
            }
            said
        };
        tokio::time::timeout(wait, fresh).await.ok()
    }

    const SOON: Duration = Duration::from_secs(5);
    const NEVER: Duration = Duration::from_millis(600);

    #[tokio::test]
    async fn a_folder_in_no_repository_is_listed_with_an_empty_one() {
        let dir = tempfile::tempdir().unwrap();
        let top = canonical(dir.path()).unwrap();
        let root = top.join("folder");
        run_git(&top, &["init", "-q", "--bare", "plain.git"]);
        write(&root, "a.txt");
        write(&root, "src/b.rs");
        write(&root, "out/c.o");
        std::fs::write(root.join(".gitignore"), "out/\n").unwrap();
        let mut watcher = Watcher::plain(&root, &top.join("plain.git")).unwrap();
        // No git dir of its own is watched.
        assert_eq!(watcher.git_dir, None);
        let listing = watcher.list().unwrap();
        // Every file is untracked: listed as in a worktree, ignored ones apart.
        assert_eq!(names(&listing), [".gitignore", "a.txt", "src/b.rs"]);
        assert_eq!(listing.ignored, ["out/"]);
        assert_eq!(watched(&watcher), ["", "src"]);
        changes(&mut watcher, NEVER).await;
        write(&root, "src/d.rs");
        assert!(changes(&mut watcher, SOON).await);
        let listing = watcher.list().unwrap();
        assert_eq!(
            names(&listing),
            [".gitignore", "a.txt", "src/b.rs", "src/d.rs"]
        );
        // Without the empty repository, git refuses the folder.
        assert!(Watcher::new(&root).is_err());
    }

    #[tokio::test]
    async fn an_event_that_does_not_count_starts_no_burst() {
        let (_dir, root) = repo();
        let mut watcher = Watcher::new(&root).unwrap();
        let (tx, events) = mpsc::channel(2);
        watcher.events = events;
        // A folder's own change.
        std::fs::create_dir(root.join("src")).unwrap();
        let own = Event::new(EventKind::Modify(ModifyKind::Any)).add_path(root.join("src"));
        tx.try_send(Ok(own)).unwrap();
        assert!(!changes(&mut watcher, NEVER).await);
        // An error counts.
        tx.try_send(Err(notify::Error::generic("lost"))).unwrap();
        assert!(changes(&mut watcher, SOON).await);
    }

    #[tokio::test]
    async fn ignored_trees_are_neither_listed_nor_watched() {
        let (_dir, root) = repo();
        std::fs::write(root.join(".gitignore"), "ignored/\n").unwrap();
        write(&root, "ignored/deep/x.txt");
        write(&root, "src/a.rs");
        std::fs::create_dir(root.join("empty")).unwrap();
        let mut watcher = Watcher::new(&root).unwrap();
        assert!(watcher.git_dir.is_some());
        let listing = watcher.list().unwrap();
        assert_eq!(names(&listing), [".gitignore", "src/a.rs"]);
        // Listed apart, as one closed folder.
        assert_eq!(listing.ignored, ["ignored/"]);
        assert_eq!(watched(&watcher), ["", "empty", "src"]);
        // FSEvents (macOS) may still report the writes made just before the watch began.
        changes(&mut watcher, NEVER).await;
        // Nothing happens, and nothing in an ignored tree counts.
        assert!(!changes(&mut watcher, NEVER).await);
        write(&root, "ignored/deep/y.txt");
        assert!(!changes(&mut watcher, NEVER).await);
        // Nor does the git dir, apart from HEAD and the index.
        write(&root, ".git/other");
        assert!(!changes(&mut watcher, NEVER).await);
        // Nor a folder's own change (Windows reports one for the write in the ignored tree
        // above; Unix one for its mode), as told, since FSEvents coalesces it with the folder's
        // creation; a file's is.
        let modified = |kind, path: &str| {
            let event = Event::new(EventKind::Modify(kind)).add_path(root.join(path));
            Ok(event)
        };
        let metadata = ModifyKind::Metadata(notify::event::MetadataKind::Any);
        // Dropped before it is queued, on the watcher's thread.
        let queued = |event| {
            let (tx, mut queue) = mpsc::channel(1);
            forward(event, &watcher.filter, &tx);
            queue.try_recv().is_ok()
        };
        assert!(!queued(modified(ModifyKind::Any, "src")));
        assert!(!queued(modified(metadata, "src")));
        assert!(queued(modified(ModifyKind::Any, "src/a.rs")));
        // A folder removed outside the worktree drops none of its watched folders.
        let outside = notify::event::RemoveKind::Folder;
        let outside =
            Event::new(EventKind::Remove(outside)).add_path(PathBuf::from("/elsewhere/src"));
        assert!(!watcher.saw(Ok(outside)));
        assert_eq!(watched(&watcher), ["", "empty", "src"]);
        // A new folder is.
        std::fs::create_dir(root.join("fresh")).unwrap();
        assert!(changes(&mut watcher, SOON).await);
        // A file in an empty untracked directory is seen.
        write(&root, "empty/new.txt");
        assert!(changes(&mut watcher, SOON).await);
        let listing = watcher.list().unwrap();
        assert_eq!(names(&listing), [".gitignore", "empty/new.txt", "src/a.rs"]);
    }

    #[tokio::test]
    async fn a_renamed_directory_is_watched_under_its_new_name() {
        let (_dir, root) = repo();
        write(&root, "d/a.txt");
        let mut watcher = Watcher::new(&root).unwrap();
        watcher.list().unwrap();
        std::fs::rename(root.join("d"), root.join("e")).unwrap();
        assert!(changes(&mut watcher, SOON).await);
        assert_eq!(names(&watcher.list().unwrap()), ["e/a.txt"]);
        assert_eq!(watched(&watcher), ["", "e"]);
        write(&root, "e/b.txt");
        assert!(changes(&mut watcher, SOON).await);
        assert_eq!(names(&watcher.list().unwrap()), ["e/a.txt", "e/b.txt"]);
    }

    #[tokio::test]
    async fn a_directory_removed_and_made_again_gets_a_new_watch() {
        let (_dir, root) = repo();
        write(&root, "d/a.txt");
        let mut watcher = Watcher::new(&root).unwrap();
        watcher.list().unwrap();
        // Both within one burst: the old watch is gone before the re-list.
        std::fs::remove_dir_all(root.join("d")).unwrap();
        write(&root, "d/b.txt");
        assert!(changes(&mut watcher, SOON).await);
        assert_eq!(names(&watcher.list().unwrap()), ["d/b.txt"]);
        write(&root, "d/c.txt");
        assert!(changes(&mut watcher, SOON).await);
        assert_eq!(names(&watcher.list().unwrap()), ["d/b.txt", "d/c.txt"]);
    }

    #[tokio::test]
    async fn a_directory_that_becomes_ignored_loses_its_watch() {
        let (_dir, root) = repo();
        write(&root, "d/a.txt");
        let mut watcher = Watcher::new(&root).unwrap();
        watcher.list().unwrap();
        assert_eq!(watched(&watcher), ["", "d"]);
        std::fs::write(root.join(".gitignore"), "d/\n").unwrap();
        assert!(changes_but(&mut watcher, SOON, &[]).await.is_some());
        assert_eq!(names(&watcher.list().unwrap()), [".gitignore"]);
        assert_eq!(watched(&watcher), [""]);
        write(&root, "d/b.txt");
        // Only the folder made and the file written before may still come in (`changes_but`).
        let before = [root.join("d"), root.join(".gitignore")];
        assert_eq!(changes_but(&mut watcher, NEVER, &before).await, None);
    }

    #[tokio::test]
    async fn an_open_ignored_folder_is_listed_one_level_deep_and_watched() {
        let (_dir, root) = repo();
        std::fs::write(root.join(".gitignore"), ".env\nnode_modules/\n").unwrap();
        write(&root, ".env");
        write(&root, "node_modules/pkg/index.js");
        write(&root, "node_modules/top.js");
        let mut watcher = Watcher::new(&root).unwrap();
        let listing = watcher.list().unwrap();
        assert_eq!(names(&listing), [".gitignore"]);
        assert_eq!(listing.ignored, [".env", "node_modules/"]);
        // Closed: no watch, and nothing in it counts.
        assert_eq!(watched(&watcher), [""]);
        changes(&mut watcher, NEVER).await;
        write(&root, "node_modules/later.js");
        assert!(!changes(&mut watcher, NEVER).await);

        // A folder inside counts only while the one holding it is open too; an unknown one,
        // or one not ignored, never.
        let open = |watcher: &mut Watcher, folders: &[&str]| {
            watcher.open(folders.iter().map(|f| (*f).to_owned()));
            watcher.list().unwrap()
        };
        let listing = open(&mut watcher, &["node_modules/pkg", "src", "../x"]);
        assert_eq!(listing.ignored, [".env", "node_modules/"]);
        assert_eq!(watched(&watcher), [""]);
        let listing = open(&mut watcher, &["node_modules"]);
        let level = [".env", "node_modules/", "node_modules/later.js"];
        let level = [&level[..], &["node_modules/pkg/", "node_modules/top.js"]].concat();
        assert_eq!(listing.ignored, level);
        assert_eq!(watched(&watcher), ["", "node_modules"]);
        let listing = open(&mut watcher, &["node_modules", "node_modules/pkg"]);
        let deeper = ["node_modules/pkg/", "node_modules/pkg/index.js"];
        assert!(
            deeper
                .iter()
                .all(|path| listing.ignored.contains(&(*path).to_owned()))
        );
        assert_eq!(watched(&watcher), ["", "node_modules", "node_modules/pkg"]);
        assert!(!listing.truncated);
        // Open, a change in it counts.
        write(&root, "node_modules/pkg/more.js");
        assert!(changes(&mut watcher, SOON).await);
        let listing = watcher.list().unwrap();
        assert!(
            listing
                .ignored
                .contains(&"node_modules/pkg/more.js".to_owned())
        );

        // Closing it drops its watch and what it held.
        let listing = open(&mut watcher, &["node_modules/pkg"]);
        assert_eq!(listing.ignored, [".env", "node_modules/"]);
        assert_eq!(watched(&watcher), [""]);
        changes(&mut watcher, NEVER).await;
        write(&root, "node_modules/pkg/last.js");
        assert!(!changes(&mut watcher, NEVER).await);

        // A file that becomes ignored, or stops being ignored, moves between the lists.
        write(&root, "notes.txt");
        std::fs::write(root.join(".gitignore"), "node_modules/\nnotes.txt\n").unwrap();
        assert!(changes(&mut watcher, SOON).await);
        let listing = watcher.list().unwrap();
        assert_eq!(names(&listing), [".env", ".gitignore"]);
        assert_eq!(listing.ignored, ["node_modules/", "notes.txt"]);

        // An open folder that cannot be read is neither listed nor watched.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let modules = root.join("node_modules");
            let mode = |mode| std::fs::set_permissions(&modules, PermissionsExt::from_mode(mode));
            mode(0o000).unwrap();
            let listing = open(&mut watcher, &["node_modules"]);
            mode(0o755).unwrap();
            assert_eq!(listing.ignored, ["node_modules/", "notes.txt"]);
            assert_eq!(watched(&watcher), [""]);
        }
    }

    #[tokio::test]
    async fn the_caps_hold_for_a_huge_ignored_folder() {
        let (_dir, root) = repo();
        // Ignored without a `.gitignore`: nothing else is listed.
        std::fs::write(root.join(".git/info/exclude"), "huge/\n").unwrap();
        let mut watcher = Watcher::new(&root).unwrap();
        assert_eq!(watcher.most.entries, MAX_FILES);
        // A small cap, so the test writes a few files rather than `MAX_FILES`.
        let cap = 40;
        watcher.most = Room::full(cap);
        let huge = root.join("huge");
        std::fs::create_dir_all(huge.join("a")).unwrap();
        std::fs::write(huge.join("a/x"), "").unwrap();
        // With "huge/" and "a/": one short of the cap.
        for i in 0..cap - 2 {
            std::fs::write(huge.join(format!("f{i:06}")), "").unwrap();
        }
        watcher.open(["huge".to_owned(), "huge/a".to_owned()]);
        let listing = watcher.list().unwrap();
        assert!(listing.files.is_empty());
        // Room for "huge/a" and its file: the last of the others is left out.
        assert_eq!(listing.ignored.len(), cap);
        assert_eq!(listing.ignored[..3], ["huge/", "huge/a/", "huge/a/x"]);
        let last = format!("huge/f{:06}", cap - 4);
        assert_eq!(listing.ignored.last(), Some(&last));
        assert!(listing.truncated);
        assert_eq!(watched(&watcher), ["", "huge", "huge/a"]);
        // Past the cap, a folder inside is not listed at all, nor watched. The folder now holds
        // one entry more than the cap, all read whatever order it lists them in: the two written
        // last sort first and are kept.
        for i in 0..2 {
            std::fs::write(huge.join(format!("e{i:06}")), "").unwrap();
        }
        let listing = watcher.list().unwrap();
        assert_eq!(listing.ignored.len(), cap);
        let first = [
            "huge/",
            "huge/a/",
            "huge/e000000",
            "huge/e000001",
            "huge/f000000",
        ];
        assert_eq!(listing.ignored[..5], first);
        let last = format!("huge/f{:06}", cap - 5);
        assert_eq!(listing.ignored.last(), Some(&last));
        assert!(listing.truncated);
        assert_eq!(watched(&watcher), ["", "huge"]);
    }

    /// `café` as macOS's file APIs used to write it: `e` and a combining acute accent (NFD).
    pub const NFD: &str = "cafe\u{301}";
    /// The same name precomposed (NFC), as git on macOS lists it (`core.precomposeUnicode`).
    pub const NFC: &str = "caf\u{e9}";

    /// The name git lists for a folder made as [`NFD`]: NFC on macOS, as written elsewhere.
    pub fn listed_nfd() -> &'static str {
        pick(cfg!(target_os = "macos"), NFC, NFD)
    }

    /// `yes` if `on`, else `no`, with no branch (each platform's coverage takes one side).
    pub fn pick<T>(on: bool, yes: T, no: T) -> T {
        let mut both = [Some(no), Some(yes)];
        both[usize::from(on)].take().unwrap()
    }

    #[tokio::test]
    async fn a_folder_named_in_nfd_is_listed_watched_and_made_again() {
        let (_dir, root) = repo();
        write(&root, &format!("{NFD}/a.txt"));
        let mut watcher = Watcher::new(&root).unwrap();
        let name = listed_nfd();
        let listed = |file: &str| format!("{name}/{file}");
        assert_eq!(names(&watcher.list().unwrap()), [listed("a.txt")]);
        assert_eq!(watched(&watcher), ["", name]);
        changes(&mut watcher, NEVER).await;
        // A file written in it (by either name) is seen.
        write(&root, &format!("{NFD}/b.txt"));
        assert!(changes(&mut watcher, SOON).await);
        let both = [listed("a.txt"), listed("b.txt")];
        assert_eq!(names(&watcher.list().unwrap()), both);
        // Removed and made again within one burst, it is watched again.
        std::fs::remove_dir_all(root.join(NFD)).unwrap();
        write(&root, &format!("{NFD}/c.txt"));
        assert!(changes(&mut watcher, SOON).await);
        assert_eq!(names(&watcher.list().unwrap()), [listed("c.txt")]);
        assert_eq!(watched(&watcher), ["", name]);
        write(&root, &format!("{NFD}/d.txt"));
        assert!(changes(&mut watcher, SOON).await);
        let both = [listed("c.txt"), listed("d.txt")];
        assert_eq!(names(&watcher.list().unwrap()), both);
    }

    #[tokio::test]
    async fn a_folder_renamed_by_case_alone_is_listed_as_git_sees_it_and_watched() {
        let (_dir, root) = repo();
        write(&root, "Src/a.txt");
        run_git(&root, &["add", "-A"]);
        let mut watcher = Watcher::new(&root).unwrap();
        assert_eq!(names(&watcher.list().unwrap()), ["Src/a.txt"]);
        changes(&mut watcher, NEVER).await;
        std::fs::rename(root.join("Src"), root.join("src")).unwrap();
        assert!(changes(&mut watcher, SOON).await);
        // A case-insensitive filesystem (macOS) still finds the tracked file under its old
        // name, so git lists only that; elsewhere it is gone and the new folder untracked.
        let insensitive = root.join("SRC").exists();
        let listed = |mac: Vec<&'static str>, other| pick(insensitive, mac, other);
        let listing = watcher.list().unwrap();
        let other = vec!["Src/a.txt", "src/a.txt"];
        assert_eq!(names(&listing), listed(vec!["Src/a.txt"], other));
        // A file written in the folder under its new name is seen, listed as git lists it.
        write(&root, "src/b.txt");
        assert!(changes(&mut watcher, SOON).await);
        let listing = watcher.list().unwrap();
        let mac = vec!["Src/a.txt", "src/b.txt"];
        let other = vec!["Src/a.txt", "src/a.txt", "src/b.txt"];
        assert_eq!(names(&listing), listed(mac, other));
        // And under its old one: the same folder there, a new one elsewhere.
        write(&root, "Src/c.txt");
        assert!(changes(&mut watcher, SOON).await);
        let listing = watcher.list().unwrap();
        let mac = vec!["Src/a.txt", "src/b.txt", "src/c.txt"];
        let other = vec!["Src/a.txt", "Src/c.txt", "src/a.txt", "src/b.txt"];
        assert_eq!(names(&listing), listed(mac, other));
    }

    #[tokio::test]
    async fn the_index_changes_what_is_listed() {
        let (_dir, root) = repo();
        std::fs::write(root.join(".gitignore"), "*.log\n").unwrap();
        write(&root, "x.log");
        run_git(&root, &["add", "-f", "x.log"]);
        let mut watcher = Watcher::new(&root).unwrap();
        assert_eq!(names(&watcher.list().unwrap()), [".gitignore", "x.log"]);
        // Only the index changes: the file is now untracked, so ignored.
        run_git(&root, &["rm", "-q", "--cached", "x.log"]);
        assert!(changes(&mut watcher, SOON).await);
        assert_eq!(names(&watcher.list().unwrap()), [".gitignore"]);
    }

    #[tokio::test]
    async fn a_folder_outside_git_cannot_be_watched() {
        let dir = tempfile::tempdir().unwrap();
        let err = Watcher::new(dir.path()).err().unwrap();
        let message = err.to_string();
        assert!(
            message.starts_with("git rev-parse --absolute-git-dir failed"),
            "{message}"
        );
    }

    /// How many descriptors this process holds on `dir` or anything inside it (`lsof`).
    #[cfg(target_os = "macos")]
    fn held_inside(dir: &Path) -> usize {
        let out = std::process::Command::new("lsof")
            .args(["-n", "-P", "-Fn", "-p", &std::process::id().to_string()])
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&out.stdout);
        let dir = dir.to_str().unwrap();
        out.lines()
            .filter_map(|line| line.strip_prefix('n'))
            .filter(|path| path.starts_with(dir))
            .count()
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn a_deep_tree_holds_a_bounded_number_of_descriptors() {
        let (_dir, root) = repo();
        for i in 0..60 {
            write(&root, &format!("a{i}/b/c/d/x.txt"));
        }
        let mut watcher = Watcher::new(&root).unwrap();
        watcher.list().unwrap();
        assert_eq!(watcher.dirs.len(), 241);
        // The worktree itself, whatever it holds (a watch per folder held 843 here).
        let held = held_inside(&root);
        assert!(held <= 1, "{held} descriptors inside the worktree");
    }

    #[test]
    fn only_changes_in_counted_folders_count() {
        let root = Path::new("/w");
        let filter = Filter {
            root: root.to_owned(),
            git_dir: Some(PathBuf::from("/w/.git")),
            dirs: BTreeSet::from(["".to_owned(), "src".to_owned(), "a/b".to_owned()]),
            trees: BTreeSet::from(["new".to_owned()]),
            folded: false,
            every: false,
            dropped: false,
        };
        let counts = |path: &str| filter.counts(&root.join(path));
        // Names as git lists them: another case or a name that is not ASCII is another folder.
        assert!(!counts("SRC/a.rs"));
        assert!(!counts("NEW/x"));
        assert!(!counts("caf\u{e9}/a.rs"));
        assert_eq!(filter.key("Src/É"), "Src/É");
        // The folders, and what they hold directly.
        assert!(counts(""));
        assert!(counts("top.rs"));
        assert!(counts("src"));
        assert!(counts("src/a.rs"));
        assert!(counts("a/b/c.rs"));
        // The folder above a counted one only through what the worktree holds.
        assert!(counts("a"));
        assert!(!counts("a/x.rs"));
        assert!(!counts("src/deep/a.rs"));
        assert!(!counts("target/debug/x.o"));
        // Anything under an untracked folder.
        assert!(counts("new/a/b/c.txt"));
        assert!(counts("new/x"));
        assert!(!counts("newer/a/b"));
        // The git dir: HEAD and the index only.
        assert!(counts(".git/HEAD"));
        assert!(counts(".git/index"));
        assert!(!counts(".git/index.lock"));
        assert!(!counts(".git/refs/HEAD"));
        // Nothing outside the worktree.
        assert!(!filter.counts(Path::new("/elsewhere/a.rs")));
        assert!(!filter.counts(Path::new("/w-other/a.rs")));
        let event = |kind, path: &str| Ok(Event::new(kind).add_path(root.join(path)));
        let create = EventKind::Create(notify::event::CreateKind::File);
        assert!(filter.wants(&event(create, "src/b.rs")));
        assert!(!filter.wants(&event(create, "target/b.o")));
        // A rescan, an overflow or an error: anything may have changed.
        let rescan =
            event(EventKind::Other, "target").map(|e| e.set_flag(notify::event::Flag::Rescan));
        assert!(filter.wants(&rescan));
        assert!(filter.wants(&Ok(Event::new(EventKind::Other))));
        assert!(filter.wants(&Err(notify::Error::generic("lost"))));
    }

    #[test]
    fn on_apfs_names_count_in_any_case_and_any_unicode_form() {
        let root = Path::new("/w");
        let mut filter = Filter {
            root: root.to_owned(),
            folded: true,
            ..Filter::default()
        };
        assert_eq!(filter.key("Src/Ab"), "src/ab");
        filter.dirs = ["", "Src"].iter().map(|dir| filter.key(dir)).collect();
        filter.trees = BTreeSet::from([filter.key("New")]);
        let counts = |path: &str| filter.counts(&root.join(path));
        assert!(counts("src/b.txt"));
        assert!(counts("SRC/b.txt"));
        assert!(counts("NEW/deep/x"));
        assert!(!counts("target/x.o"));
        assert!(!counts("Src/deep/x.o"));
        // Not ASCII: NFD on disk, NFC as git lists it; it always counts.
        assert!(counts("cafe\u{301}/b.txt"));
        assert!(counts("target/\u{e9}.o"));
    }

    #[test]
    fn only_what_counts_is_queued() {
        let filter = Mutex::new(Filter {
            root: PathBuf::from("/w"),
            dirs: BTreeSet::from(["".to_owned()]),
            ..Filter::default()
        });
        let (tx, mut rx) = mpsc::channel(4);
        let event = |kind, path: &str| Ok(Event::new(kind).add_path(PathBuf::from(path)));
        let read = EventKind::Access(notify::event::AccessKind::Any);
        let create = EventKind::Create(notify::event::CreateKind::File);
        forward(event(read, "/w/a"), &filter, &tx);
        forward(event(create, "/w/target/x"), &filter, &tx);
        assert!(rx.try_recv().is_err());
        forward(event(create, "/w/a"), &filter, &tx);
        let got = rx.try_recv().unwrap().unwrap();
        assert_eq!(got.paths, [PathBuf::from("/w/a")]);
    }

    #[test]
    fn what_an_event_names_is_told_apart() {
        let mut filter = Filter {
            root: PathBuf::from("/w"),
            git_dir: Some(PathBuf::from("/w/.git")),
            dirs: BTreeSet::from(["".to_owned(), "src".to_owned()]),
            ..Filter::default()
        };
        let event = |paths: &[&str]| {
            let event = Event::new(EventKind::Any);
            Ok(paths.iter().fold(event, |e, p| e.add_path(p.into())))
        };
        let named = |paths: &[&str], git, any| Touched {
            paths: paths.iter().map(|&p| p.to_owned()).collect(),
            git,
            any,
        };
        let mut touched = Touched::default();
        // Those that count alone.
        filter.touch(&event(&["/w/a", "/w/src/b", "/w/target/x"]), &mut touched);
        assert_eq!(touched, named(&["a", "src/b"], false, false));
        filter.touch(&event(&["/w/.git/index", "/w/caf\u{e9}"]), &mut touched);
        assert_eq!(touched, named(&["a", "caf\u{e9}", "src/b"], true, false));
        // A name git may spell otherwise, a lost event, a rescan: any file.
        filter.folded = true;
        for lost in [
            event(&["/w/caf\u{e9}"]),
            event(&[]),
            Err(notify::Error::generic("lost")),
            event(&["/w/a"]).map(|e: Event| e.set_flag(notify::event::Flag::Rescan)),
        ] {
            let mut touched = named(&["a"], false, false);
            filter.touch(&lost, &mut touched);
            assert_eq!(touched, named(&[], false, true), "{lost:?}");
        }
        // As many as are kept, and one more.
        let names: Vec<String> = (0..=MAX_TOUCHED).map(|n| format!("/w/{n}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut touched = Touched::default();
        filter.touch(&event(&names[1..]), &mut touched);
        assert_eq!((touched.paths.len(), touched.any), (MAX_TOUCHED, false));
        filter.touch(&event(&names[..1]), &mut touched);
        assert_eq!(touched, named(&[], false, true));
    }

    #[test]
    fn an_event_that_does_not_fit_is_known_to_be_lost() {
        let filter = Mutex::new(Filter {
            root: PathBuf::from("/w"),
            dirs: BTreeSet::from(["".to_owned()]),
            ..Filter::default()
        });
        let (tx, _rx) = mpsc::channel(1);
        let create = EventKind::Create(notify::event::CreateKind::File);
        let send = || forward(Ok(Event::new(create).add_path("/w/a".into())), &filter, &tx);
        send();
        assert!(!lock(&filter).dropped);
        send();
        assert!(lock(&filter).dropped);
    }

    /// What the app is sent is capped; what two lists are compared by is not, nor, under one watch,
    /// the folders whose changes count.
    #[tokio::test]
    async fn a_whole_list_goes_past_what_the_app_is_sent() {
        for (strategy, folders) in [(Strategy::Root, 500_000), (Strategy::Folders, MAX_WATCHES)] {
            let (_dir, root) = repo();
            for file in ["a", "b", "x/c", "y/d"] {
                write(&root, file);
            }
            let mut watcher = Watcher::with(&root, strategy, None).unwrap();
            assert_eq!(watcher.max_folders, MAX_WATCHES);
            (watcher.most, watcher.max_folders) = (Room::full(2), 1);
            assert!(!lock(&watcher.filter).counts(&root.join("z/new")));
            let listing = watcher.list().unwrap();
            assert_eq!((names(&listing), listing.truncated), (vec!["a", "b"], true));
            assert_eq!(watcher.dirs.len(), 1);
            watcher.whole();
            assert_eq!(
                (watcher.max_folders, watcher.most.entries),
                (folders, 500_000)
            );
            // Before it lists, whatever changes in the worktree counts; after, as ever.
            let counts = |path: &str| lock(&watcher.filter).counts(&root.join(path));
            assert!(counts("z/new") && !counts(".git/config") && !counts("/z"));
            let listing = watcher.list().unwrap();
            assert_eq!(names(&listing), ["a", "b", "x/c", "y/d"]);
            assert!(!listing.truncated);
            assert_eq!(watched(&watcher), ["", "x", "y"]);
            assert!(!lock(&watcher.filter).counts(&root.join("z/new")));
            // Watched since the list before, and then no more.
            let own = watcher.strategy == Strategy::Folders;
            assert_eq!(watcher.began, own);
            write(&root, "w/e");
            watcher.settled().unwrap();
            assert!(!watcher.began);
            assert_eq!(watched(&watcher), ["", "w", "x", "y"]);
        }
        // The names' bytes neither: as many as the app is sent hold no more than this.
        let long = "n".repeat(1000);
        let names: Vec<String> = (0..4000).map(|n| format!("{long}{n}")).collect();
        let fill = |mut room: Room| room.fill(names.iter().map(String::as_str)).1;
        let (entries, bytes) = (MAX_FILES, usize::MAX);
        assert!(fill(Room::full(MAX_FILES)) && !fill(Room { entries, bytes }));
    }

    #[tokio::test]
    async fn what_changed_is_kept_from_the_first_time_it_is_asked() {
        let (_dir, root) = repo();
        write(&root, "src/a.rs");
        let mut watcher = Watcher::new(&root).unwrap();
        assert_eq!(watcher.root(), root);
        watcher.list().unwrap();
        // What came before is not kept: the files panel never asks.
        changes(&mut watcher, NEVER).await;
        write(&root, "src/b.rs");
        assert!(changes(&mut watcher, SOON).await);
        assert_eq!(watcher.touched(), Touched::default());
        changes(&mut watcher, NEVER).await;
        watcher.touched();
        write(&root, "src/c.rs");
        assert!(changes(&mut watcher, SOON).await);
        let touched = watcher.touched();
        assert!(touched.paths.contains("src/c.rs"), "{touched:?}");
        assert!(!touched.any);
        assert_eq!(watcher.touched(), Touched::default());
        // An event lost since: any file, once.
        lock(&watcher.filter).dropped = true;
        assert!(watcher.touched().any);
        assert!(!watcher.touched().any);
    }

    #[test]
    fn an_empty_batch_leaves_the_watcher_alone() {
        let calls = std::cell::Cell::new(0);
        let apply = |_| -> Result<(), Box<notify::UpdatePathsError>> {
            calls.set(calls.get() + 1);
            Ok(())
        };
        assert!(update(apply, Vec::new()).unwrap().is_empty());
        assert_eq!(calls.get(), 0);
        let ops = vec![PathOp::watch_non_recursive("a")];
        assert!(update(apply, ops).unwrap().is_empty());
        assert_eq!(calls.get(), 1);
    }

    #[tokio::test]
    async fn both_strategies_count_the_same_changes() {
        for strategy in [Strategy::Folders, Strategy::Root] {
            let (_dir, root) = repo();
            std::fs::write(root.join(".gitignore"), "ignored/\n").unwrap();
            write(&root, "ignored/x.txt");
            write(&root, "src/a.rs");
            let mut watcher = Watcher::with(&root, strategy, None).unwrap();
            assert_eq!(watcher.strategy, strategy);
            watcher.list().unwrap();
            assert_eq!(watched(&watcher), ["", "src"], "{strategy:?}");
            // Only the open ignored folders have a watch of their own under the worktree's.
            let own: Vec<&str> = watcher.own.iter().map(String::as_str).collect();
            let want: &[&str] = match strategy {
                Strategy::Folders => &["", "src"],
                Strategy::Root => &[],
            };
            assert_eq!(own, want, "{strategy:?}");
            changes(&mut watcher, NEVER).await;
            write(&root, "ignored/y.txt");
            assert!(!changes(&mut watcher, NEVER).await, "{strategy:?}");
            write(&root, "src/b.rs");
            assert!(changes(&mut watcher, SOON).await, "{strategy:?}");
            // A new untracked tree: git names its top only. Below it, only the worktree's
            // watch sees a change.
            std::fs::create_dir_all(root.join("new/deep")).unwrap();
            assert!(changes(&mut watcher, SOON).await, "{strategy:?}");
            watcher.list().unwrap();
            assert_eq!(watched(&watcher), ["", "new", "src"], "{strategy:?}");
            changes(&mut watcher, NEVER).await;
            write(&root, "new/deep/c.txt");
            let root_watch = strategy == Strategy::Root;
            let seen = changes(&mut watcher, if root_watch { SOON } else { NEVER }).await;
            assert_eq!(seen, root_watch, "{strategy:?}");
            let listing = watcher.list().unwrap();
            assert!(names(&listing).contains(&"new/deep/c.txt"));
            // A watcher error may have lost events.
            assert!(watcher.saw(Err(notify::Error::generic("lost"))));
            // Closing an open folder drops its own watch under either.
            watcher.open(["ignored".to_owned()]);
            watcher.list().unwrap();
            assert!(watcher.own.contains("ignored"), "{strategy:?}");
            // A re-list keeps the watch it has.
            watcher.list().unwrap();
            let keys = watcher.watcher.watched_paths().unwrap();
            let ignored = root.join("ignored");
            assert!(
                keys.iter().any(|watched| watched.path == ignored),
                "{keys:?}"
            );
            watcher.open([]);
            watcher.list().unwrap();
            assert!(!watcher.own.contains("ignored"), "{strategy:?}");
        }
    }

    #[test]
    fn a_failing_git_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let err = git(dir.path(), None, &["no-such-command"], 1024).unwrap_err();
        // With what git said.
        let want = "git no-such-command failed: \
            git: 'no-such-command' is not a git command. See 'git --help'.";
        assert_eq!(err.to_string(), want);
    }

    /// The listing's git within [`git::TIME_LIMIT`] (R32.2.2): a hung `ls-files` fails the
    /// listing, and is killed; a process left holding git's output holds nothing.
    #[cfg(unix)]
    #[test]
    fn a_hung_git_fails_the_listing_within_its_limit() {
        use crate::git::fake::{self, Act};
        let dir = tempfile::tempdir().unwrap();
        let init = git::command(dir.path())
            .unwrap()
            .args(["init", "-q"])
            .status();
        assert!(init.unwrap().success());
        std::fs::write(dir.path().join("a.txt"), "a").unwrap();
        let mut watcher = Watcher::new(dir.path()).unwrap();
        let hung = fake::on("ls-files", Act::Hang);
        let started = std::time::Instant::now();
        let err = watcher.list().unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut, "{err}");
        assert!(started.elapsed() < git::TIME_LIMIT * 2, "not killed");
        assert!(fake::ended(hung.hung()), "left running");
        drop(hung);
        let held = fake::on("ls-files", Act::Hold);
        let started = std::time::Instant::now();
        let listing = watcher.list().unwrap();
        assert!(
            started.elapsed() < git::TIME_LIMIT / 2,
            "waited for the holder"
        );
        assert_eq!(names(&listing), ["a.txt"]);
        drop(held);
    }

    /// A folder's own change is dropped on the watcher's thread, before it is queued
    /// (R32.2.20): never looked at on the service's runtime.
    #[test]
    fn a_folders_own_change_is_dropped_before_it_is_queued() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("a.rs"), "").unwrap();
        let event = |kind, names: &[&str]| {
            let paths = names.iter().map(|name| dir.path().join(name)).collect();
            Ok(Event {
                kind: EventKind::Modify(kind),
                paths,
                attrs: Default::default(),
            })
        };
        let metadata = ModifyKind::Metadata(notify::event::MetadataKind::Any);
        assert!(folders_own(&event(ModifyKind::Any, &["src"])));
        assert!(folders_own(&event(metadata, &["src"])));
        // A file's, or one of a folder and a file, counts; so does any other change.
        assert!(!folders_own(&event(ModifyKind::Any, &["a.rs"])));
        assert!(!folders_own(&event(ModifyKind::Any, &["src", "a.rs"])));
        assert!(!folders_own(&event(ModifyKind::Any, &["gone"])));
        let data = ModifyKind::Data(notify::event::DataChange::Any);
        assert!(!folders_own(&event(data, &["src"])));
        assert!(!folders_own(&Err(notify::Error::generic("lost"))));
    }
}

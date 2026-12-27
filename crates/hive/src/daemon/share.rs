//! The service's shared socket (29.12, `docs/spike/multiplayer.md` §3, §8): opened, changed and
//! closed to match the Sharing settings, and the teammates' connections on it.
//!
//! A connection there is a teammate's only when the kernel's peer uid names a login on the
//! Sharing list ([`crate::sharing::Store::guest`]) while sharing is on; anyone else is refused
//! before anything of theirs is read as a message, and so is `role: hook` (hook events come only
//! through the owner's own `0600` socket). Connections not seated yet, refused ones until closed,
//! are bounded ([`PENDING`], [`PENDING_PER_UID`]), and a `hello` is read with a small limit
//! ([`HELLO_LIMIT`]). A teammate's
//! app is welcomed with who it is (`welcome.you`) and then served as a session of its own
//! (29.13a, [`super::session`]): it is sent the shared spaces and their projects, its every
//! request is checked against [`super::roles`] before any work, its role and every place it
//! names in a shared space (29.13b), then done as the owner's would be, for its session only; and
//! its queue and rate are capped (D29.10). Removing a person from the list, changing their
//! role, the shared spaces or the group, or turning sharing off closes their connections at once:
//! each connection belongs to the opening of the socket it came through (its generation), and
//! only the current one seats anyone.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use hive_protocol::{
    Control, Frame, FrameCodec, FrameType, Guest, PROTOCOL_VERSION, Role, ShareRole, Sharing,
};
use tokio::io::AsyncReadExt;
use tokio::net::UnixStream;
use tokio::net::unix::OwnedReadHalf;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio_util::codec::{FramedRead, FramedWrite};

use super::State;
use super::app::{Ended, Limits, MAX_APP_ID, out, write_watched};
use super::roles::{self, Place, Rule};
use super::session::{GUEST_CAP, IN_FLIGHT, Rate, Scope, Session};
use crate::VERSION;
use crate::sharing::{self, Id, Store, Users};
use crate::terminal::Input;

/// Why a service cannot be shared: only a remote Linux one can (spike §3, Stage 26 Q5).
pub const UNAVAILABLE: &str = "Only the Hive of a remote Linux host can be shared";
/// The most teammates' connections at once (Q10).
pub const GUESTS: usize = 8;
/// The most connections of one person at once (two laptops, Q10).
pub const PER_PERSON: usize = 2;
/// The most connections on the shared socket not seated yet (looked up, or waiting for their
/// `hello`); one past it is closed at once.
pub const PENDING: usize = GUESTS + 4;
/// The most of those of one uid.
pub const PENDING_PER_UID: usize = PER_PERSON + 1;
/// The most refused connections still read before they close ([`refuse`]): a pool of their
/// own, so refusals never take a listed teammate's place among the [`PENDING`].
pub const REFUSING: usize = 16;
/// The most of those of one uid.
pub const REFUSING_PER_UID: usize = 3;
/// The largest `hello` read on the shared socket, in bytes: a real one is about 200.
pub const HELLO_LIMIT: usize = 4096;
/// How long a connection on the shared socket has to send its `hello`.
const HELLO_WAIT: Duration = Duration::from_secs(10);
/// How long a refusal's write may take: a peer that does not read never holds the task.
const REFUSAL_WAIT: Duration = Duration::from_secs(2);
/// How often one uid's refusals are logged at most.
const LOG_EVERY: Duration = Duration::from_secs(60);

/// The service's sharing: its settings, who is who, the open shared socket and the teammates
/// connected through it.
pub(super) struct Share {
    pub(super) store: Store,
    users: Arc<dyn Users>,
    /// The owner's login name, looked up once (a lookup may block: sssd, LDAP).
    owner: String,
    /// Why this service cannot be shared; `None` when it can.
    unavailable: Option<&'static str>,
    /// The shared folders' parent ([`sharing::root`]).
    root: PathBuf,
    /// Held while the socket is closed or opened again, and while it ends: one at a time,
    /// though `open` is let go while the terminals ring and rescope (R32.5.5).
    applying: Mutex<()>,
    /// Whether a new group's (or the first) socket is being opened: the service counts as
    /// shared meanwhile, as when `open` stayed locked and its callers waited for the new one.
    regrouping: AtomicBool,
    open: Mutex<Option<Open>>,
    /// Why sharing is on but its socket is not open; none while sharing is off.
    error: Mutex<Option<String>>,
    guests: Mutex<Vec<Seat>>,
    /// The last opening of the socket given ([`Open::generation`]).
    generation: AtomicU64,
    /// The connections not seated yet, by uid.
    pending: Mutex<HashMap<u32, usize>>,
    /// The refused connections still read before they close, by uid.
    refusing: Mutex<HashMap<u32, usize>>,
    /// When each uid's refusal, or each person's request refused, was last logged.
    logged: Mutex<HashMap<String, Instant>>,
    /// When each teammate (by login) last had `gh` run for them (29.13b), across their sessions
    /// and reconnects.
    asked: Mutex<HashMap<String, Instant>>,
    /// The people listed, as last applied (29.14a): someone added floors every terminal.
    applied: Mutex<std::collections::BTreeSet<String>>,
    /// The answers of the last pull requests, runs and job logs opened ([`OpenKey`]), for
    /// [`GH_KEPT`]: a teammate is served from them.
    answers: Mutex<HashMap<OpenKey, Kept>>,
    /// When each teammate (by login) wrote, edited, resolved, reopened or deleted comments
    /// within the last [`COMMENTS_WINDOW`] (D29.10, Q13), across their sessions and reconnects.
    written: Mutex<HashMap<String, Vec<Instant>>>,
    /// The health of the shared worktrees read for a teammate's project list, by path, and
    /// when ([`HEALTH_KEPT`]).
    health: Mutex<HashMap<String, (Instant, Option<hive_protocol::WorktreeStatus>)>>,
    /// Each teammate's (by login) git budget ([`GIT_PER_PERSON`]), across their sessions.
    git: Mutex<HashMap<String, Arc<tokio::sync::Semaphore>>>,
}

/// The most requests that run git over a worktree (changes, seen marks, commits, blame,
/// search, branches, a file's base, a session's files, a watch starting) one teammate has at
/// work at once, across their apps (29.18): each is a
/// `git status` and more, so eight teammates with 16 each would be 128 at once.
pub const GIT_PER_PERSON: usize = 2;

/// Whether a teammate's request runs git over a worktree off the frame loop.
fn runs_git(request: &Control) -> bool {
    matches!(
        request,
        Control::ListChanges { .. }
            | Control::MarkSeen { .. }
            | Control::ListCommits { .. }
            | Control::WhoWrote { .. }
            | Control::SearchFiles { .. }
            | Control::ListBranches { .. }
            // Its base read through git (a merge base, a blob, a rename).
            | Control::OpenFile { .. }
            | Control::ListSessionFiles { .. }
            // Held while the watch starts: a watcher, a listing and a `git status`.
            | Control::WatchWorktree { .. }
    )
}

impl Share {
    /// A place in the teammate `login`'s git budget, held until dropped; `None` when they have
    /// [`GIT_PER_PERSON`] at work already. Only the people with some at work are kept.
    pub(super) fn git_place(&self, login: &str) -> Option<tokio::sync::OwnedSemaphorePermit> {
        let mut budgets = lock(&self.git);
        budgets.retain(|_, budget| budget.available_permits() < GIT_PER_PERSON);
        let budget = budgets
            .entry(login.to_owned())
            .or_insert_with(|| Arc::new(tokio::sync::Semaphore::new(GIT_PER_PERSON)));
        budget.clone().try_acquire_owned().ok()
    }
}

/// How long a teammate waits between two GitHub requests (29.13b), whichever kind and project,
/// from any of their apps: `gh` runs on the owner's login and its rate limit (5000 an hour).
pub const GH_EVERY: Duration = Duration::from_secs(3);
/// How long an opened pull request, run or job log is answered from what was fetched, to a
/// teammate: the lists' own interval.
pub const GH_KEPT: Duration = crate::github::INTERVAL;
/// The most answers kept at once.
const ANSWERS: usize = 256;
/// The most bytes of answers kept at once (29.18), as they go out.
const ANSWER_BYTES: usize = 16 << 20;

/// The bytes `replies` take as they go out; past any cap when they cannot be written.
fn answer_bytes(replies: &[Control]) -> usize {
    serde_json::to_vec(replies).map_or(usize::MAX, |bytes| bytes.len())
}

/// Answers kept: when they were fetched, the replies, and their bytes ([`answer_bytes`]).
type Kept = (Instant, Vec<Control>, usize);

/// What a pull request, run or job log opened is: its kind, its project and its number.
pub(super) type OpenKey = (&'static str, String, u64);

/// The key of `request`, when it opens a pull request, a run or a job log.
pub(super) fn open_key(request: &Control) -> Option<OpenKey> {
    match request {
        Control::OpenPull { project, number } => Some(("pull", project.clone(), *number)),
        Control::OpenRun { project, run } => Some(("run", project.clone(), *run)),
        Control::OpenJobLog { project, job } => Some(("job", project.clone(), *job)),
        _ => None,
    }
}

/// The open shared socket: the group it was opened for, where, its accepting task, and which
/// opening it is.
struct Open {
    group: String,
    dir: PathBuf,
    id: Id,
    task: JoinHandle<()>,
    generation: u64,
}

/// A teammate's connection, of the socket's opening `generation`, closed when woken; seated
/// with that `role` and those shared `spaces`, and its app launch's id.
struct Seat {
    id: u64,
    login: String,
    role: ShareRole,
    spaces: Vec<String>,
    app_id: Option<String>,
    generation: u64,
    close: Arc<Notify>,
}

/// A connection counted in a pool of connections by uid ([`Share::admit`],
/// [`Share::refusing`]) until dropped.
struct Pending<'a> {
    pool: &'a Mutex<HashMap<u32, usize>>,
    uid: u32,
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        let mut pool = lock(self.pool);
        let count = pool.entry(self.uid).or_default();
        *count = count.saturating_sub(1);
        if *count == 0 {
            pool.remove(&self.uid);
        }
    }
}

/// A connection of `uid` counted in `pool`; `None` past `total` in all or `each` of that uid.
fn count_in(
    pool: &Mutex<HashMap<u32, usize>>,
    uid: u32,
    (total, each): (usize, usize),
) -> Option<Pending<'_>> {
    let mut counts = lock(pool);
    let all: usize = counts.values().sum();
    let mine = counts.get(&uid).copied().unwrap_or_default();
    if all >= total || mine >= each {
        return None;
    }
    *counts.entry(uid).or_default() += 1;
    Some(Pending { pool, uid })
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Share {
    /// `can`: whether this service may be shared (a remote Linux one).
    pub fn new(store: Store, users: Arc<dyn Users>, root: PathBuf, can: bool) -> Self {
        let me = nix::unistd::getuid().as_raw();
        let owner = users.name(me).unwrap_or_else(|| format!("uid {me}"));
        Self {
            store,
            users,
            owner,
            unavailable: (!can).then_some(UNAVAILABLE),
            root,
            applying: Mutex::default(),
            regrouping: AtomicBool::new(false),
            open: Mutex::default(),
            error: Mutex::default(),
            guests: Mutex::default(),
            generation: AtomicU64::new(0),
            pending: Mutex::default(),
            refusing: Mutex::default(),
            logged: Mutex::default(),
            asked: Mutex::default(),
            answers: Mutex::default(),
            applied: Mutex::default(),
            written: Mutex::default(),
            health: Mutex::default(),
            git: Mutex::default(),
        }
    }

    fn group_names(&self) -> Vec<String> {
        self.users
            .groups()
            .into_iter()
            .map(|(_, name)| name)
            .collect()
    }

    /// A connection of `uid` not seated yet, counted; `None` past [`PENDING`] in all or
    /// [`PENDING_PER_UID`] of that uid.
    fn admit(&self, uid: u32) -> Option<Pending<'_>> {
        count_in(&self.pending, uid, (PENDING, PENDING_PER_UID))
    }

    /// A refused connection of `uid` still read before it closes, counted; `None` past
    /// [`REFUSING`] in all or [`REFUSING_PER_UID`] of that uid (it is then closed at once).
    fn refusing(&self, uid: u32) -> Option<Pending<'_>> {
        count_in(&self.refusing, uid, (REFUSING, REFUSING_PER_UID))
    }

    /// `name` as a teammate, while the socket's opening `generation` is the current one (so
    /// sharing is on) and they are on the list as last applied; else why not.
    fn listed(&self, name: Option<&str>, generation: u64) -> Result<Guest, Unlisted> {
        let current = lock(&self.open).as_ref().map(|open| open.generation);
        if current != Some(generation) {
            let why = format!("{}'s Hive is no longer shared", self.owner);
            return Err(Unlisted::Refused(why));
        }
        let who = name.unwrap_or("this user");
        let Some(guest) = name.and_then(|name| self.store.guest(name)) else {
            let why = format!("{who} is not on {}'s Sharing list", self.owner);
            return Err(Unlisted::Refused(why));
        };
        // Only once the list that has them is applied (29.14a): someone just added never reads
        // what the terminals printed before their floor. Saved but not applied yet: busy, so
        // their link tries again (the orchestrator's default).
        if !lock(&self.applied).contains(&guest.name) {
            let why = format!(
                "{}'s Hive is applying its Sharing list; trying again",
                self.owner
            );
            return Err(Unlisted::Applying(why));
        }
        Ok(guest)
    }

    /// Whether a refusal of `who` (a uid, or a person's request) is logged now: at most once
    /// every [`LOG_EVERY`] each, so a peer that keeps connecting, or asking, cannot fill
    /// `daemon.log`.
    /// Whether `gh` may run now for the teammate `login`: not within [`GH_EVERY`] of their last
    /// one; if so, noted as now.
    pub(super) fn github_due(&self, login: &str, now: Instant) -> bool {
        let mut asked = lock(&self.asked);
        let recent = |at: &Instant| now.saturating_duration_since(*at) < GH_EVERY;
        // Bounded: only the teammates who asked within the last few seconds.
        asked.retain(|_, at| recent(at));
        let due = !asked.contains_key(login);
        if due {
            asked.insert(login.to_owned(), now);
        }
        due
    }

    /// The answers kept for `key`, fetched less than [`GH_KEPT`] before `now`.
    pub(super) fn answered(&self, key: &OpenKey, now: Instant) -> Option<Vec<Control>> {
        let answers = lock(&self.answers);
        let (at, replies, _) = answers.get(key)?;
        (now.saturating_duration_since(*at) < GH_KEPT).then(|| replies.clone())
    }

    /// Keeps `replies`, fetched at `now`, as the answers for `key`; the stale ones go, and the
    /// oldest while there are more than [`ANSWERS`] or [`ANSWER_BYTES`] in all (a job log's
    /// tail is up to 1 MiB, a pull request's up to a frame's 4 MiB: 29.18). An answer larger
    /// than that alone is not kept.
    pub(super) fn keep_answers(&self, key: OpenKey, replies: Vec<Control>, now: Instant) {
        let bytes = answer_bytes(&replies);
        let mut answers = lock(&self.answers);
        answers.retain(|_, (at, _, _)| now.saturating_duration_since(*at) < GH_KEPT);
        if bytes > ANSWER_BYTES {
            return;
        }
        answers.insert(key, (now, replies, bytes));
        // Bounded by the answers kept: each turn takes one.
        for _ in 0..answers.len() {
            let total = (answers.values()).fold(0usize, |all, (_, _, n)| all.saturating_add(*n));
            if answers.len() <= ANSWERS && total <= ANSWER_BYTES {
                return;
            }
            let oldest = answers.iter().min_by_key(|(_, (at, _, _))| *at);
            let oldest = oldest.map(|(key, _)| key.clone());
            answers.retain(|key, _| Some(key) != oldest.as_ref());
        }
    }

    fn log_now(&self, who: String, now: Instant) -> bool {
        let mut logged = lock(&self.logged);
        let recent = logged
            .get(&who)
            .is_some_and(|at| now.saturating_duration_since(*at) < LOG_EVERY);
        if !recent {
            logged.insert(who, now);
        }
        !recent
    }

    /// The ids of the shared spaces, as the Sharing list has them.
    pub(super) fn spaces(&self) -> Vec<String> {
        self.store.get().spaces
    }

    /// The owner's login name.
    pub(super) fn owner(&self) -> &str {
        &self.owner
    }

    /// Whether the teammate `login` may write a comment now (D29.10): fewer than
    /// [`COMMENTS_MOST`] within the [`COMMENTS_WINDOW`] before `now`, across their sessions and
    /// reconnects; if so, counted.
    pub(super) fn comment_due(&self, login: &str, now: Instant) -> bool {
        let mut written = lock(&self.written);
        let recent = |at: &Instant| now.saturating_duration_since(*at) < COMMENTS_WINDOW;
        // Bounded: only the times within the window, at most `COMMENTS_MOST` a person.
        for times in written.values_mut() {
            times.retain(recent);
        }
        written.retain(|_, times| !times.is_empty());
        let times = written.entry(login.to_owned()).or_default();
        let due = times.len() < COMMENTS_MOST;
        if due {
            times.push(now);
        }
        due
    }

    /// Counts the teammate `login`'s resolve, reopen or delete `request` at `now` against their
    /// comment cap ([`Share::comment_due`], D29.10 as Q13 extends it): `Err` with the cap's
    /// message past it ([`past_cap`]). The owner's (no `login`) and any other request are not counted here
    /// (adds and edits are, before they run: [`served_as`]). A change counted is given back
    /// ([`Share::uncount`]) when it turns out to change nothing (an unknown or hidden comment, a
    /// resolve of a resolved one, a refused delete): only a change goes to every session, which
    /// is what the cap keeps the other sessions from waiting on.
    pub(super) fn count_change(
        &self,
        login: Option<&str>,
        request: &crate::comments::Request,
        now: Instant,
    ) -> Result<Option<Counted>, String> {
        use crate::comments::Request;
        let what = match request {
            Request::Resolve { resolved: true, .. } => "resolve",
            Request::Resolve { .. } => "reopen",
            Request::Delete { .. } => "delete",
            _ => return Ok(None),
        };
        let Some(login) = login else {
            return Ok(None);
        };
        if !self.comment_due(login, now) {
            return Err(past_cap(what));
        }
        let login = login.to_owned();
        Ok(Some(Counted { login, at: now }))
    }

    /// Gives back a change [`Share::count_change`] counted, which changed nothing.
    pub(super) fn uncount(&self, counted: Counted) {
        let mut written = lock(&self.written);
        let Some(times) = written.get_mut(&counted.login) else {
            return;
        };
        if let Some(at) = times.iter().position(|at| *at == counted.at) {
            times.remove(at);
        }
        if times.is_empty() {
            written.remove(&counted.login);
        }
    }
}

/// A teammate's change to the comments counted against their cap ([`Share::count_change`]):
/// whose, and when.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Counted {
    login: String,
    at: Instant,
}

/// Why a teammate's comment request is refused past their cap, `what` it would have done: the
/// comment's own failure (`error`), as the app shows any other (D29.10).
fn past_cap(what: &str) -> String {
    let minute = COMMENTS_WINDOW.as_secs();
    format!(
        "Cannot {what} the comment: you wrote or changed comments {COMMENTS_MOST} times in the last {minute} seconds; wait a little"
    )
}

/// The most comments one teammate writes, edits, resolves, reopens or deletes in
/// [`COMMENTS_WINDOW`] (D29.10; resolves and deletes since Q13, [`Share::count_change`]).
pub const COMMENTS_MOST: usize = 30;
/// The sliding window of [`COMMENTS_MOST`].
pub const COMMENTS_WINDOW: Duration = Duration::from_secs(60);

impl State {
    /// Settings → Sharing as it is now. It looks up the owner's groups: run it off the async
    /// threads.
    pub(super) fn sharing_message(&self) -> Control {
        let share = &self.share;
        let error = lock(&share.error).clone();
        Control::Sharing {
            sharing: share.store.get(),
            owner: share.owner.clone(),
            groups: share.group_names(),
            spaces: self.projects.space_choices(),
            unavailable: share.unavailable.map(str::to_owned),
            error: error.or_else(|| share.store.problem()),
        }
    }

    /// Checks and saves `sharing`, then opens, changes or closes the shared socket to match:
    /// the reply for the app. It looks up users and groups: run it off the async threads.
    /// The Sharing list without the ids of spaces that are gone (a hand-edited list, a spaces
    /// file restored): defence in depth, as a new space's id is never an old one's. The list is
    /// saved without them; when it cannot be, a warning says so, and the cut list is still the
    /// one in use.
    fn pruned(&self) -> Sharing {
        let current = self.projects.space_choices();
        let kept = |id: &str| current.iter().any(|space| space.id == id);
        if let Err(err) = self.share.store.narrow(kept) {
            eprintln!(
                "hive: warning: cannot drop the spaces that are gone from the Sharing list: {err}"
            );
        }
        self.share.store.get()
    }

    /// The space `id` is being deleted: it leaves the Sharing list first, saved, and every
    /// teammate who could see it is closed, so a space made later with its id (they are given
    /// again) is never shared unasked. Why not, when the list cannot be saved: the space is then
    /// not deleted. It saves a file: run it off the async threads.
    pub(super) fn unshare_space(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let mut sharing = self.share.store.get();
        if !sharing.spaces.iter().any(|s| s == id) {
            return Ok(());
        }
        sharing.spaces.retain(|s| s != id);
        (self.share.store.set(sharing))
            .map_err(|err| format!("Cannot take the space off the Sharing list: {err}"))?;
        self.apply_sharing();
        Ok(())
    }

    /// A space delete was answered: the Sharing list is applied again, so an id another app of
    /// the owner's shared again meanwhile (between [`State::unshare_space`] and the delete) is
    /// dropped and the teammates who could see it are closed. It saves a file: run it off the
    /// async threads.
    pub(super) fn after_space_deleted(self: &Arc<Self>) {
        self.apply_sharing();
    }

    pub(super) fn set_sharing(self: &Arc<Self>, sharing: Sharing) -> Control {
        let failed = |message: String| Control::SharingFailed { message };
        let share = &self.share;
        if let Some(why) = share.unavailable {
            return failed(why.to_owned());
        }
        let (groups, spaces) = (share.group_names(), self.projects.space_choices());
        let context = sharing::Context {
            owner: &share.owner,
            groups: &groups,
            spaces: &spaces,
            users: share.users.as_ref(),
        };
        if let Err(message) = sharing::check(&sharing, &context) {
            return failed(message);
        }
        let before = share.store.get().people;
        let gone: Vec<String> = (before.into_iter())
            .filter(|was| !sharing.people.iter().any(|p| p.login == was.login))
            .map(|person| person.login)
            .collect();
        if let Err(err) = share.store.set(sharing) {
            return failed(format!("Cannot save the Sharing settings: {err}"));
        }
        self.apply_sharing();
        self.forget_people(&gone);
        self.sharing_message()
    }

    /// The people `gone` from the Sharing list leave no seen marks and no mentions (29.17): the
    /// owner's room in `seen.json` counts on it.
    fn forget_people(&self, gone: &[String]) {
        for login in gone {
            if let Err(err) = self.seen.forget_guest(login) {
                eprintln!("hive: warning: cannot drop the seen marks of {login}: {err}");
            }
        }
        self.forget_mentions(&|login, _| gone.iter().any(|g| g == login));
    }

    /// Who a comment of the worktree `path` may mention (29.17), by login and display name: the
    /// Sharing list's people and the owner, when `path` is in a shared space; else no one.
    pub(super) fn mentionable(&self, path: &str) -> Option<Vec<(String, String)>> {
        // Nothing shared: nothing to resolve.
        if self.share.spaces().is_empty() || !self.in_shared(&[Place::Folder(path.to_owned())]) {
            return None;
        }
        let people = self.share.store.get().people.into_iter();
        let people = people.map(|person| (person.login, person.display));
        Some(
            people
                .chain([(self.owner_author().login, String::new())])
                .collect(),
        )
    }

    /// The mentions of `login` (`session`'s person) as `session` gets them (29.17): a
    /// teammate's only of the shared spaces' worktrees, whatever the file holds (defence in
    /// depth: the cleanup at a change of the Sharing list already drops the others).
    pub(super) fn mentions_of(
        &self,
        session: &Session,
        login: &str,
    ) -> Vec<hive_protocol::multiplayer::Mention> {
        let items = self.mentions.list(login);
        if session.owner() || items.is_empty() {
            return items;
        }
        let (shared, _) = self.shared_worktrees();
        (items.into_iter())
            .filter(|m| shared.contains(&m.worktree))
            .collect()
    }

    /// The worktrees of the shared spaces' projects, by their paths as followed (never resolved:
    /// a folder not there yet, a volume not mounted, keeps its mentions); and whether every one
    /// of those projects was listed (one whose `git worktree list` failed lists none).
    fn shared_worktrees(&self) -> (std::collections::HashSet<String>, bool) {
        let scope = self.shared_scope();
        let projects = self.projects.list();
        let shared: Vec<_> = projects.iter().filter(|p| scope.holds(p)).collect();
        let whole = shared.iter().all(|p| p.error.is_none());
        let paths = (shared.iter()).flat_map(|p| p.worktrees.iter().map(|w| w.path.clone()));
        (paths.collect(), whole)
    }

    /// Keeps only the mentions of people on the Sharing list now (and the owner's) in its
    /// shared spaces' worktrees (29.17): a person removed, a space unshared or a worktree gone
    /// takes theirs along.
    fn prune_mentions(&self) {
        // With none kept, nothing is listed (the projects' listing is not refreshed for it).
        if self.mentions.is_empty() {
            return;
        }
        let people: Vec<String> = (self.share.store.get().people.into_iter())
            .map(|person| person.login)
            .collect();
        let owner = self.owner_author().login;
        // A project whose worktrees could not be listed now (git failing, its folder away for a
        // moment) keeps every mention: only people taken off the list lose theirs then.
        let (shared, whole) = self.shared_worktrees();
        self.forget_mentions(&|login, m| {
            let listed = login == owner || people.iter().any(|p| p == login);
            !listed || (whole && !shared.contains(&m.worktree))
        });
    }

    /// Opens the shared socket when sharing is on (again, for another group: a new opening),
    /// closes it when it is off, and closes the connections of every teammate no longer on the
    /// list or of an opening that is not the current one. It looks up groups: run it off the
    /// async threads.
    pub(super) fn apply_sharing(self: &Arc<Self>) {
        let share = &self.share;
        let sharing = self.pruned();
        let wanted = (share.unavailable.is_none() && sharing.on).then_some(&sharing.group);
        let current = self.reopen(wanted);
        // As seated: the same opening, the same role and the same shared spaces (as a set: a
        // reorder changes nothing anyone sees).
        let spaces = |list: &[String]| {
            list.iter()
                .cloned()
                .collect::<std::collections::BTreeSet<_>>()
        };
        let listed = |seat: &Seat| {
            let person = sharing.people.iter().find(|p| p.login == seat.login);
            current == Some(seat.generation)
                && person.is_some_and(|p| p.role == seat.role)
                && spaces(&sharing.spaces) == spaces(&seat.spaces)
        };
        for seat in lock(&share.guests).iter().filter(|seat| !listed(seat)) {
            seat.close.notify_one();
        }
        // Terminals entering the shared scope are floored, those leaving it unwatched by
        // teammates (29.14a); someone newly listed never reads what was printed before (the
        // orchestrator's defaults).
        self.rescope(current.is_some());
        // A teammate no longer a listed Collaborator drives nothing (29.14b).
        let collaborators: std::collections::HashSet<String> = match current {
            Some(_) => (sharing.people.iter())
                .filter(|p| p.role == ShareRole::Collaborator)
                .map(|p| p.login.clone())
                .collect(),
            None => std::collections::HashSet::new(),
        };
        self.drives_listed(&collaborators);
        let now: std::collections::BTreeSet<String> = match current {
            Some(_) => sharing.people.iter().map(|p| p.login.clone()).collect(),
            None => std::collections::BTreeSet::new(),
        };
        let mut applied = lock(&share.applied);
        if now.difference(&applied).next().is_some() {
            self.floor_all();
        }
        *applied = now;
        self.prune_mentions();
        // What presence names follows the shared spaces (29.15).
        self.reshow_presence();
    }

    /// [`State::apply_sharing`]'s socket: closed, or opened again for another group (`wanted`,
    /// none while sharing is off); its opening now. One at a time ([`Share::applying`]).
    fn reopen(self: &Arc<Self>, wanted: Option<&String>) -> Option<u64> {
        let share = &self.share;
        let _applying = lock(&share.applying);
        let regroup = {
            let mut open = lock(&share.open);
            if wanted.is_none() {
                *lock(&share.error) = None;
            }
            let changed = open.as_ref().map(|open| &open.group) != wanted;
            let regroup = changed.then_some(wanted).flatten();
            // Shared from before the old socket closes until the new one is stored.
            share.regrouping.store(regroup.is_some(), Ordering::SeqCst);
            if changed {
                if let Some(old) = open.take() {
                    old.task.abort();
                    sharing::close(&old.dir, old.id);
                }
                *lock(&share.error) = None;
            }
            regroup
        };
        if let Some(group) = regroup {
            // Its terminals can be watched once it accepts anyone, never what they printed
            // before (29.14a). Not with `open` held (R32.5.5): a terminal leaving the scope goes
            // back to its opener, who is told so while the service is shared ([`State::shared`]
            // locks `open`). Nor the group lookup, which may block (sssd, LDAP).
            self.ring_all();
            self.rescope(true);
            let gid = self.gid_of(group);
            let mut open = lock(&share.open);
            match gid.and_then(|gid| self.open_shared(group, gid)) {
                Ok(opened) => *open = Some(opened),
                Err(err) => {
                    eprintln!("hive: cannot share this Hive: {err}");
                    *lock(&share.error) = Some(err);
                }
            }
            share.regrouping.store(false, Ordering::SeqCst);
        }
        lock(&share.open).as_ref().map(|open| open.generation)
    }

    /// The id of `group`, one this process is in.
    fn gid_of(&self, group: &str) -> Result<u32, String> {
        let groups = self.share.users.groups();
        let found = groups.into_iter().find(|(_, name)| name == group);
        let (gid, _) = found.ok_or_else(|| format!("you are no longer in the group {group:?}"))?;
        Ok(gid)
    }

    /// The shared socket for `group` (of id `gid`), accepting teammates, as a new opening.
    fn open_shared(self: &Arc<Self>, group: &str, gid: u32) -> Result<Open, String> {
        let share = &self.share;
        let uid = nix::unistd::getuid().as_raw();
        let dir = sharing::dir(&share.root, uid);
        let (listener, id) = sharing::open(&dir, uid, gid).map_err(|err| err.to_string())?;
        let generation = share.generation.fetch_add(1, Ordering::Relaxed);
        let listener = Arc::new(listener);
        let accept: Accept = Box::new(move || {
            let listener = listener.clone();
            Box::pin(async move { listener.accept().await.map(|(stream, _)| stream) })
        });
        let task = tokio::spawn(accept_guests(accept, self.clone(), generation));
        Ok(Open {
            group: group.to_owned(),
            dir,
            id,
            task,
            generation,
        })
    }

    /// Whether the shared socket is open, or being opened for a new group (`welcome.shared`).
    /// Both read under `open`, which [`State::reopen`] holds as it changes either: never a moment
    /// between the old socket's close and the flag set.
    pub(super) fn shared(&self) -> bool {
        let open = lock(&self.share.open);
        open.is_some() || self.share.regrouping.load(Ordering::SeqCst)
    }

    /// The service ends: the shared socket and folder go, and every teammate's connection.
    pub(super) fn end_sharing(&self) {
        // After an apply under way, which would open it again.
        let _applying = lock(&self.share.applying);
        if let Some(open) = lock(&self.share.open).take() {
            open.task.abort();
            sharing::close(&open.dir, open.id);
        }
        for seat in lock(&self.share.guests).iter() {
            seat.close.notify_one();
        }
    }
}

/// How long a failed accept on the shared socket waits before the next (e.g. no file left).
const ACCEPT_RETRY: Duration = Duration::from_millis(100);

/// The next connection on the shared socket (a fake in tests). Boxed, so `accept_guests` has
/// one instantiation, as line coverage needs.
type Accept = Box<
    dyn FnMut() -> std::pin::Pin<Box<dyn Future<Output = std::io::Result<UnixStream>> + Send>>
        + Send,
>;

/// Serves each connection `accept` gives (the shared socket's opening `generation`), until the
/// task is aborted.
async fn accept_guests(mut accept: Accept, state: Arc<State>, generation: u64) {
    loop {
        match accept().await {
            Ok(stream) => drop(tokio::spawn(guest(stream, state.clone(), generation))),
            Err(_) => tokio::time::sleep(ACCEPT_RETRY).await,
        }
    }
}

/// Reads a `hello` of at most [`HELLO_LIMIT`] bytes, by hand, so a larger frame is never
/// buffered: `None` for anything else.
async fn read_hello(read: &mut OwnedReadHalf) -> Option<Control> {
    let mut header = [0u8; 9];
    read.read_exact(&mut header).await.ok()?;
    let [kind, _, _, _, _, len @ ..] = header;
    let len = u32::from_be_bytes(len) as usize;
    if kind != 0 || len > HELLO_LIMIT {
        return None;
    }
    let mut payload = vec![0; len];
    read.read_exact(&mut payload).await.ok()?;
    serde_json::from_slice(&payload).ok()
}

/// Why a connection is not a teammate's (`Share::listed`).
#[derive(Debug, PartialEq)]
enum Unlisted {
    /// For good: sharing is off, or they are not on the Sharing list.
    Refused(String),
    /// Not yet: they are on the list as saved, not yet as applied.
    Applying(String),
}

impl From<Unlisted> for Outcome {
    fn from(unlisted: Unlisted) -> Self {
        match unlisted {
            Unlisted::Refused(why) => Self::Refused(why),
            Unlisted::Applying(why) => Self::Busy(why),
        }
    }
}

/// How a connection on the shared socket ends its handshake.
enum Outcome {
    /// Welcomed: its seat's id and close, who it is and its app launch's id.
    Seated(u64, Arc<Notify>, Guest, Option<String>),
    /// Of another version: told so (no terminal count: restarting is the owner's, Q5).
    Mismatch,
    /// Refused for good (`error`).
    Refused(String),
    /// No seat for it now (`busy`): its link tries again later.
    Busy(String),
}

/// A connection on the shared socket of the opening `generation`: refused before anything of
/// it is read unless the kernel names a person on the Sharing list while that opening is
/// current; then its `hello` must be an app's of this version, with a seat free; then it is
/// welcomed and served ([`served`]).
async fn guest(stream: UnixStream, state: Arc<State>, generation: u64) {
    let share = &state.share;
    // No credentials: `(uid_t) -1`, which names nobody.
    let uid = stream.peer_cred().map_or(u32::MAX, |cred| cred.uid());
    let Some(pending) = share.admit(uid) else {
        return;
    };
    let users = share.users.clone();
    let name = tokio::task::spawn_blocking(move || users.name(uid)).await;
    let name = name.ok().flatten();
    let (mut read, write) = stream.into_split();
    let writer = FramedWrite::new(write, FrameCodec);
    let outcome = match share.listed(name.as_deref(), generation) {
        Err(unlisted) => unlisted.into(),
        Ok(_) => {
            let hello = tokio::time::timeout(HELLO_WAIT, read_hello(&mut read)).await;
            seat(&state, name.as_deref(), generation, hello.ok().flatten())
        }
    };
    let reply = match outcome {
        Outcome::Seated(id, close, you, app_id) => {
            drop(pending);
            return served(&state, writer, read, (id, close, you, app_id)).await;
        }
        Outcome::Mismatch => Control::VersionMismatch {
            protocol: PROTOCOL_VERSION,
            version: VERSION.to_owned(),
            terminals: None,
        },
        Outcome::Refused(message) => {
            let who = name
                .as_deref()
                .map_or_else(|| format!("uid {uid}"), str::to_owned);
            if share.log_now(format!("uid {uid}"), Instant::now()) {
                eprintln!("hive: refused a connection on the shared socket ({who}): {message}");
            }
            Control::Error { message }
        }
        Outcome::Busy(message) => Control::Busy { message },
    };
    // Out of the pool of connections waiting to be seated; counted in the refused ones' until
    // its socket is closed, so a flood of refusals is bounded and never takes a listed
    // teammate's place. Past their bound, it is told why and closed at once.
    drop(pending);
    let draining = share.refusing(uid);
    let drain = if draining.is_some() {
        DRAIN_WAIT
    } else {
        Duration::ZERO
    };
    let _ = tokio::time::timeout(REFUSAL_WAIT, refuse(writer, read, &reply, drain)).await;
    drop(draining);
}

/// How long a refused connection is read after its refusal, at most.
const DRAIN_WAIT: Duration = Duration::from_millis(300);

/// Writes `reply`, ends the connection's writing (FIN), then reads what the peer still sends
/// until it closes, at most [`HELLO_LIMIT`] bytes for at most `drain`, all dropped. A refusal comes before a byte of
/// the peer's is read, often before the joining bridge has written the app's `hello`; had the
/// service closed at once, that write would fail (EPIPE) and end the bridge before it passed
/// the refusal on to the app, which then saw the link drop with no reason.
async fn refuse(
    mut writer: FramedWrite<tokio::net::unix::OwnedWriteHalf, FrameCodec>,
    mut read: OwnedReadHalf,
    reply: &Control,
    drain: Duration,
) {
    use tokio::io::AsyncWriteExt;
    if writer.send(Frame::control(0, reply)).await.is_err() {
        return;
    }
    let _ = writer.get_mut().shutdown().await;
    let drained = async {
        let mut buf = [0u8; 512];
        let mut left = HELLO_LIMIT;
        while left > 0 {
            match read.read(&mut buf).await {
                Ok(n @ 1..) => left = left.saturating_sub(n),
                _ => return,
            }
        }
    };
    let _ = tokio::time::timeout(drain, drained).await;
}

/// What `hello` earns a teammate `name` of the opening `generation`, checked again with the
/// seats held, so a person removed or a socket closed meanwhile is never seated. The same
/// person's app launch (`app_id`) takes over its seat still open (a stale one after a silent
/// drop, spike §4); another one of theirs needs a seat of its own.
fn seat(state: &State, name: Option<&str>, generation: u64, hello: Option<Control>) -> Outcome {
    let share = &state.share;
    let mut guests = lock(&share.guests);
    let owner = &share.owner;
    let app_id = match &hello {
        Some(Control::Hello { app_id, .. }) => app_id.clone(),
        _ => None,
    };
    let same =
        |seat: &Seat, login: &str| seat.login == login && app_id.is_some() && seat.app_id == app_id;
    match hello {
        Some(Control::Hello {
            role: Role::Hook, ..
        }) => Outcome::Refused("hook events come only through the owner's own socket".into()),
        Some(Control::Hello {
            protocol, version, ..
        }) if protocol != PROTOCOL_VERSION || version != VERSION => Outcome::Mismatch,
        Some(Control::Hello { app_id: id, .. })
            if id.as_ref().is_some_and(|id| id.len() > MAX_APP_ID) =>
        {
            Outcome::Refused(format!("an app_id is at most {MAX_APP_ID} bytes"))
        }
        // Presence names an app by it (29.18).
        Some(Control::Hello {
            app_id: Some(id), ..
        }) if !sharing::printable(&id) => {
            Outcome::Refused("an app_id holds no control or direction characters".into())
        }
        Some(Control::Hello { .. }) => match share.listed(name, generation) {
            Err(unlisted) => unlisted.into(),
            Ok(guest) => {
                // Taken over: its session leaves now (so its end says nothing of the service's
                // life) and closes, and its seat is this one's.
                if let Some(at) = guests.iter().position(|s| same(s, &guest.name)) {
                    let old = guests.remove(at);
                    state.apps.remove_id(old.id);
                    old.close.notify_one();
                }
                if guests.len() >= GUESTS {
                    return Outcome::Busy(format!(
                        "{owner}'s Hive has {GUESTS} teammates connected already"
                    ));
                }
                if guests.iter().filter(|s| s.login == guest.name).count() >= PER_PERSON {
                    return Outcome::Busy(format!(
                        "you are connected to {owner}'s Hive from {PER_PERSON} apps already"
                    ));
                }
                let seat = Seat {
                    // Its session's id too.
                    id: state.session_id(),
                    login: guest.name.clone(),
                    role: guest.role,
                    spaces: share.store.get().spaces,
                    app_id: app_id.clone(),
                    generation,
                    close: Arc::default(),
                };
                let outcome = Outcome::Seated(seat.id, seat.close.clone(), guest, app_id);
                guests.push(seat);
                outcome
            }
        },
        _ => Outcome::Refused("expected a hello message".into()),
    }
}

/// A seated teammate: welcomed, then served as a session of its own until it closes, is closed
/// (a takeover, the Sharing list) or goes past a cap (D29.10): its queue (its writer ends), or
/// its rate. Its `bye` ends only its own session (spike §4).
async fn served(
    state: &Arc<State>,
    mut writer: FramedWrite<tokio::net::unix::OwnedWriteHalf, FrameCodec>,
    read: OwnedReadHalf,
    (id, close, you, app_id): (u64, Arc<Notify>, Guest, Option<String>),
) {
    let welcome = Control::Welcome {
        version: VERSION.to_owned(),
        distro: None,
        warning: None,
        you: Some(you.clone()),
        shared: true,
    };
    // A failed write shows as the end of its reads.
    let _ = writer.send(Frame::control(0, &welcome)).await;
    let (control_tx, control_rx) = tokio::sync::mpsc::unbounded_channel();
    let (terminal_tx, terminal_rx) = tokio::sync::mpsc::unbounded_channel();
    let (stop_tx, stop) = tokio::sync::mpsc::unbounded_channel();
    let scope = state.scope_if(true);
    let space = scope.as_ref().and_then(Scope::first);
    let session = Session::new(
        id,
        Some(you),
        (app_id, None),
        space,
        control_tx,
        terminal_tx,
    );
    let session = Arc::new(session.closed_by(close).bounded(IN_FLIGHT));
    state.apps.lock().push(session.clone());
    let limits = Limits {
        cap: GUEST_CAP,
        stop,
    };
    let watched = (Some(limits), session.spectating.clone());
    let writing = write_watched(out(writer), control_rx, terminal_rx, watched);
    let mut writing = tokio::spawn(writing);
    state.welcome_guest(&session);
    // The terminals open, to watch (29.14a): of those projects' worktrees.
    state.terminals_to(&session);
    tokio::task::block_in_place(|| state.welcome_mentions(&session));
    state.presence_join(&session);
    let mut reader = FramedRead::new(read, FrameCodec);
    let mut rate = Rate::default();
    let ended = loop {
        tokio::select! {
            frame = reader.next() => {
                let Some(Ok(frame)) = frame else { break Ended::Dropped };
                if let Err(why) = rate.count(Instant::now(), &frame) {
                    let _ = stop_tx.send(why);
                    // Its writer says why, then ends.
                    let _ = tokio::time::timeout(LIMIT_WAIT, &mut writing).await;
                    break Ended::Dropped;
                }
                if guest_frame(state, &session, frame).await {
                    break Ended::Bye { end: false };
                }
            }
            () = session.close.notified() => break Ended::Replaced,
            // Past its queue's cap (it said why), or the peer is gone.
            _ = &mut writing => break Ended::Dropped,
        }
    };
    writing.abort();
    lock(&state.share.guests).retain(|seat| seat.id != id);
    state.presence_leave(&session, &ended);
    if let Some(gone) = state.unseat(&session, ended).await
        && let Some(life) = state.life.get()
    {
        let _ = life.send(gone).await;
    }
}

/// How long a teammate's writer has to say why its session was dropped (its `limit`).
const LIMIT_WAIT: Duration = Duration::from_secs(3);

/// Acts on one frame of a teammate's `session`: every request is checked against the role
/// table ([`roles::rule`]) and the shared spaces before any work, then done as the owner's is,
/// for this session. True for its `bye`, the last one.
pub(super) async fn guest_frame(state: &Arc<State>, session: &Arc<Session>, frame: Frame) -> bool {
    let role = session.guest().map_or(ShareRole::Viewer, |g| g.role);
    // Its terminal input: a Collaborator's, to its own terminals only (the channels it opened),
    // until 29.14 hands others over.
    if frame.kind == FrameType::Terminal {
        if role == ShareRole::Collaborator {
            state.input(session, frame.channel, Input::Data(frame.payload));
        }
        return false;
    }
    let refusal = match frame.to_control() {
        // Its views past 20 a second are dropped, silently (29.15, D29.10).
        Ok(Control::View { .. }) if !state.view_taken(session) => return false,
        Ok(request) => match roles::rule(&request) {
            Rule::Bye => return true,
            Rule::Serve(need, places)
                if may(role, need) && tokio::task::block_in_place(|| state.in_shared(&places)) =>
            {
                match served_as(state, session, &request) {
                    Some(refusal) => refusal,
                    None => {
                        serve(state, session, (frame.channel, request)).await;
                        return false;
                    }
                }
            }
            Rule::Serve(..) | Rule::NotAllowed => {
                let request = roles::name(&request);
                let who = session.guest().map_or("", |g| g.name.as_str());
                // At the default level (the service has no other), without the payload, at
                // most once a minute per person and request.
                if state
                    .share
                    .log_now(format!("{who} {request}"), Instant::now())
                {
                    eprintln!("hive: not allowed for {who}: {request}");
                }
                Control::NotAllowed { request }
            }
            Rule::Unexpected => unexpected(),
        },
        Err(_) => unexpected(),
    };
    state.reply(session, 0, &refusal);
    false
}

/// Why a teammate's allowed `request` is not done now, if it is not: its session has
/// [`IN_FLIGHT`] requests at work already, or it asked GitHub the same about the same project
/// within [`GH_EVERY`] (`gh` runs on the owner's login and rate limit). Else its place is taken.
fn served_as(state: &State, session: &Session, request: &Control) -> Option<Control> {
    let now = Instant::now();
    let kept = open_key(request).is_some_and(|key| state.share.answered(&key, now).is_some());
    if asks_github(request) && !kept {
        let login = session.guest().map_or("", |g| g.name.as_str());
        if !state.share.github_due(login, now) {
            let message = format!("you asked GitHub for something less than {GH_EVERY:?} ago");
            return Some(Control::Busy { message });
        }
    }
    if !session.begin() {
        let message = format!("your app asked for more than {IN_FLIGHT} things at once");
        return Some(Control::Busy { message });
    }
    if runs_git(request) {
        let login = session.guest().map_or("", |g| g.name.as_str());
        match state.share.git_place(login) {
            Some(place) => session.hold(place),
            None => {
                session.done();
                let message =
                    format!("you have {GIT_PER_PERSON} requests reading git at work already");
                return Some(Control::Busy { message });
            }
        }
    }
    // Past the cap, the comment's own failure, as the app shows any other (D29.10). A resolve
    // or delete is counted when it runs, only if it changes something
    // (`Share::count_change`).
    let what = match request {
        Control::AddComment { .. } => Some("add"),
        Control::EditComment { .. } => Some("edit"),
        _ => None,
    };
    if let Some(what) = what {
        let login = session.guest().map_or("", |g| g.name.as_str());
        if !state.share.comment_due(login, now) {
            session.done();
            let message = past_cap(what);
            return Some(Control::Error { message });
        }
    }
    None
}

/// Whether a teammate's request runs `gh`.
fn asks_github(request: &Control) -> bool {
    matches!(
        request,
        Control::ListPulls { .. }
            | Control::OpenPull { .. }
            | Control::ListRuns { .. }
            | Control::OpenRun { .. }
            | Control::OpenJobLog { .. }
            | Control::CreateIssueWorktree { .. }
    )
}

/// Does a teammate's allowed request, holding its place ([`Session::begin`]) in the task it
/// starts, if any. Its selected space, its project list and its reload are its own session's:
/// nothing of the owner's lists is forgotten or listed again for it (that is the owner's app's
/// to ask), and nothing goes to the other sessions. Anything else is done as the owner's
/// request is (`app::app_frame`), for this session.
async fn serve(state: &Arc<State>, session: &Arc<Session>, (channel, request): (u32, Control)) {
    match request {
        Control::SelectSpace { id } => {
            session.select(&id);
            tokio::task::block_in_place(|| state.welcome_guest(session));
        }
        Control::ListProjects => tokio::task::block_in_place(|| state.welcome_guest(session)),
        Control::Resync => {
            state.snapshot_for(session).await;
            // A reloaded UI cleared its list with the welcome replayed (29.17).
            tokio::task::block_in_place(|| state.resynced(session));
        }
        // Its `bye` is ruled before, so this is never the end of its session. Its lists never
        // skip their interval, and what it opens is answered from the last fetch within
        // `GH_KEPT`: `gh` runs on the owner's login and rate limit.
        request => {
            match open_key(&request).and_then(|key| state.share.answered(&key, Instant::now())) {
                Some(kept) => {
                    for reply in &kept {
                        state.reply(session, 0, reply);
                    }
                }
                None => {
                    let frame = Frame::control(channel, &super::unforced(request));
                    let _ = super::app::app_frame(state, session, frame).await;
                }
            }
        }
    }
    session.done();
}

impl State {
    /// Keeps the `replies` of an open (`key`, [`open_key`]) for teammates; nothing for other
    /// requests.
    pub(super) fn keep_opened(&self, key: Option<OpenKey>, replies: &[Control]) {
        if let Some(key) = key {
            self.share
                .keep_answers(key, replies.to_vec(), Instant::now());
        }
    }
}

/// Whether a teammate of `role` may do what needs `need` (§3: a Viewer's is everyone's).
fn may(role: ShareRole, need: ShareRole) -> bool {
    need == ShareRole::Viewer || role == ShareRole::Collaborator
}

/// Whether a relative `path` from an app stays in its folder: only names, no `..`, no root,
/// and none of them `.git` in any case (R32.5.3: a teammate reads nothing of it, as nothing in
/// it is written, #56). One longer than any path is refused before it is walked: a check of it
/// costs a lookup per folder ([`Resolved::inside`]).
fn relative(path: &str) -> bool {
    if path.len() > crate::file::PATH_LIMIT {
        return false;
    }
    let path = Path::new(path);
    (path.components()).all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        && !crate::file::in_git(path)
}

/// The followed worktrees, each resolved once for a request, with whether a shared space
/// holds its project.
struct Resolved(Vec<(PathBuf, bool)>);

impl Resolved {
    fn new(projects: &[hive_protocol::Project], scope: &Scope) -> Self {
        let worktrees = projects
            .iter()
            .flat_map(|p| p.worktrees.iter().map(move |w| (p, w)));
        let resolved = worktrees.filter_map(|(project, worktree)| {
            let real = crate::paths::canonical(Path::new(&worktree.path)).ok()?;
            Some((real, scope.holds(project)))
        });
        Self(resolved.collect())
    }

    /// Whether `folder`, resolved (`..` and links followed), is in a shared worktree: the one
    /// holding it most deeply (as `projects::place`) is a shared project's, and holds no
    /// worktree of a project that is not (another space's project inside a shared one's
    /// folder: its files would show through the shared one's listings, its search, its changes).
    fn held(&self, folder: &Path) -> bool {
        self.holder(folder).is_some()
    }

    /// `folder` resolved and the shared worktree holding it, when [`Resolved::held`].
    fn holder(&self, folder: &Path) -> Option<(PathBuf, &PathBuf)> {
        let folder = crate::paths::canonical(folder).ok()?;
        let holders = self.0.iter().filter(|(real, _)| folder.starts_with(real));
        let (real, shared) = holders.max_by_key(|(real, _)| real.as_os_str().len())?;
        let unshared_in = (self.0.iter()).any(|(inner, shared)| !shared && inner.starts_with(real));
        (*shared && !unshared_in).then_some((folder, real))
    }

    /// Whether `path` in `worktree` is in a shared worktree: [`relative`], and the deepest of its
    /// folders that is there (a link as itself, so a dangling one is refused when resolved)
    /// [`Resolved::held`], and, resolved, not in its worktree's `.git` either (a link into it,
    /// R32.5.3).
    fn inside(&self, worktree: &str, path: &str) -> bool {
        if !relative(path) {
            return false;
        }
        let full = Path::new(worktree).join(path);
        let there = full.ancestors().find(|a| a.symlink_metadata().is_ok());
        let held = there.and_then(|there| self.holder(there));
        held.is_some_and(|(there, real)| crate::file::not_git(real, there).is_ok())
    }
}

/// Whether a file's new `name` is one name: no folder, not `.` or `..`.
fn one_name(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    matches!(
        (parts.next(), parts.next()),
        (Some(Component::Normal(_)), None)
    ) && !name.contains(['/', '\\'])
}

impl State {
    /// Whether every one of `places` a teammate's request names is in a shared space (spike
    /// §8, service side 2). It lists the projects and resolves paths: off the frame loop.
    fn in_shared(&self, places: &[Place]) -> bool {
        let scope = self.shared_scope();
        let projects = self.projects.list();
        let resolved = Resolved::new(&projects, &scope);
        places.iter().all(|place| match place {
            Place::Folder(path) => resolved.held(Path::new(path)),
            Place::In(worktree, path) => resolved.inside(worktree, path),
            Place::Name(name) => one_name(name),
            Place::Project(id) => (projects.iter()).any(|p| p.id == *id && scope.holds(p)),
            Place::Space(id) => scope.has_space(id),
            Place::Token(token, path) => (self.projects.named(token))
                .is_some_and(|worktree| resolved.inside(&worktree, path)),
            // In the shared scope now (`rescope`): the session's own rule is the watch's.
            Place::Terminal(id) => self.in_scope().contains(id),
        })
    }
}

impl State {
    /// Whether a teammate may read a path of the worktree `worktree`, as [`State::in_shared`]
    /// checks an `open_file` ([`Place::Folder`] and [`Place::In`]), the projects listed once for
    /// every path asked (36.19). It resolves paths: off the frame loop.
    pub(super) fn readable(&self, worktree: &str) -> impl Fn(&str) -> bool {
        let resolved = Resolved::new(&self.projects.list(), &self.shared_scope());
        let shared = resolved.held(Path::new(worktree));
        move |path| shared && resolved.inside(worktree, path)
    }
}

fn unexpected() -> Control {
    Control::Error {
        message: "unexpected message from the app".to_owned(),
    }
}

impl State {
    /// What a teammate's session gets when it joins: the shared spaces and their projects,
    /// with health. The statuses are not noted as sent: the other sessions may not have them.
    pub(super) fn welcome_guest(&self, session: &Session) {
        let scope = self.scope_if(true);
        session.reply(0, &self.projects.spaces_message(), scope.as_ref());
        let mut projects = tokio::task::block_in_place(|| self.projects.list());
        let space = session.space().unwrap_or_default();
        // Only its selected space's projects (29.18: never the owner's current space's, which
        // it is not sent), from what was read within `HEALTH_KEPT`: a teammate asking again and
        // again runs git at most once per worktree in that time.
        let shown = |p: &hive_protocol::Project| {
            scope.as_ref().is_some_and(|s| s.holds(p)) && self.projects.in_space(p, &space)
        };
        let health = projects.iter_mut().filter(|p| shown(p)).collect();
        tokio::task::block_in_place(|| self.share.health(health, Instant::now()));
        let projects = Control::Projects { projects };
        session.reply(0, &projects, scope.as_ref());
        // What presence may name: the worktrees some app was sent (29.15).
        self.reshow_presence();
    }
}

/// How long a worktree's health read for a teammate's project list is given again (29.18).
pub const HEALTH_KEPT: Duration = Duration::from_secs(5);

impl Share {
    /// The status of the worktree `path` was sent at `now`: kept as its health, when its health
    /// is kept (so only shared worktrees read for a teammate are).
    pub(super) fn health_sent(
        &self,
        path: &str,
        status: &Option<hive_protocol::WorktreeStatus>,
        now: Instant,
    ) {
        if let Some(kept) = lock(&self.health).get_mut(path) {
            *kept = (now, status.clone());
        }
    }

    /// Gives every worktree of `projects` its status: the one read within [`HEALTH_KEPT`]
    /// before `now`, else read now and kept. Only the worktrees read in that time are kept.
    fn health(&self, projects: Vec<&mut hive_protocol::Project>, now: Instant) {
        let fresh = |at: &Instant| now.saturating_duration_since(*at) < HEALTH_KEPT;
        lock(&self.health).retain(|_, (at, _)| fresh(at));
        for project in projects {
            let statuses: Vec<_> = (project.worktrees.iter())
                .map(|w| {
                    let kept = lock(&self.health).get(&w.path).map(|(_, s)| s.clone());
                    kept.unwrap_or_else(|| {
                        let status = crate::health::of(project, w, None);
                        lock(&self.health).insert(w.path.clone(), (now, status.clone()));
                        status
                    })
                })
                .collect();
            for (w, status) in project.worktrees.iter_mut().zip(statuses) {
                w.status = status;
            }
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(super) mod testing;

#[cfg(test)]
mod hostile;

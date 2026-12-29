//! One session per app connection (29.13a, `docs/spike/multiplayer.md` §4): who it is, its link
//! (`app_id`, `keep_secs`), the channels it knows terminals by, what its files panel watches, its
//! `view`, the lists it was sent, and its queue to the app.
//!
//! Every message the service sends goes through a session: the owner's get it as it is; a
//! teammate's only as [`roles::audience`] lets it, filtered to the shared spaces. A terminal's
//! messages travel on the service's own terminal id (its `HIVE_TERMINAL_ID`) and are put on the
//! channel each session knows the terminal by ([`Channels`]); a session that does not know it
//! gets nothing of it, except an owner's, which gets an id it does not use itself as it is (the
//! terminals a dropped app left, before they are attached, 26.16).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
#[cfg(unix)]
use std::time::Instant;

#[cfg(unix)]
use hive_protocol::FrameType;
use hive_protocol::{Control, Frame, Guest, Project, Space, Worktree};
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinHandle;

use super::Watching;
use super::roles::{self, Audience};
use super::timeline::View;

/// The most frames waiting to be written to a teammate's app (D29.10, as the app's own
/// `QUEUE_FRAMES`, 26.19). Teammates join a remote Linux service only, so the caps are Unix's.
#[cfg(unix)]
pub const QUEUE_FRAMES: usize = 1024;
/// The most bytes waiting to be written to a teammate's app (D29.10).
#[cfg(unix)]
pub const QUEUE_BYTES: usize = 64 << 20;
/// The most control and data frames a teammate's app sends in [`RATE_WINDOW`] (D29.10).
#[cfg(unix)]
pub const RATE: usize = 1000;
/// The most bytes a teammate's app sends in [`RATE_WINDOW`] (D29.10).
#[cfg(unix)]
pub const RATE_BYTES: usize = 16 << 20;
#[cfg(unix)]
const RATE_WINDOW: Duration = Duration::from_secs(1);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whose app a session is: the owner's (`None`, on the owner's own `0600` socket), or a
/// teammate's, on the shared socket (29.12): who the kernel says they are.
pub(super) type Who = Option<Guest>;

/// The channels a session knows terminals by, both ways: its own channel (the one its app picked
/// in `open_terminal`, or attached on) and the terminal's id in the service.
#[derive(Default)]
pub(super) struct Channels {
    terminals: HashMap<u32, u32>,
    channels: HashMap<u32, u32>,
}

impl Channels {
    /// The terminal the session's `channel` names: the one mapped; for an owner's, the id itself
    /// when the channel is not mapped (today's single app, and a kept terminal before it is
    /// attached).
    pub(super) fn terminal(&self, channel: u32, owner: bool) -> Option<u32> {
        match self.terminals.get(&channel) {
            Some(terminal) => Some(*terminal),
            None => owner.then_some(channel),
        }
    }

    /// The session's channel for `terminal`: the one mapped; else, with `fallback` (an owner's
    /// session, for a terminal no session has: a kept one not attached yet, 26.16), the id itself
    /// when the session does not use that number for another terminal.
    pub(super) fn channel(&self, terminal: u32, fallback: bool) -> Option<u32> {
        match self.channels.get(&terminal) {
            Some(channel) => Some(*channel),
            None => (fallback && !self.terminals.contains_key(&terminal)).then_some(terminal),
        }
    }

    /// The session knows `terminal` by `channel` from now on.
    pub(super) fn map(&mut self, channel: u32, terminal: u32) {
        if let Some(old) = self.terminals.insert(channel, terminal) {
            self.channels.remove(&old);
        }
        if let Some(old) = self.channels.insert(terminal, channel) {
            self.terminals.remove(&old);
        }
    }

    /// `terminal` ended.
    pub(super) fn unmap(&mut self, terminal: u32) {
        if let Some(channel) = self.channels.remove(&terminal) {
            self.terminals.remove(&channel);
        }
    }

    /// Whether the session knows `terminal` by a channel it mapped.
    pub(super) fn maps(&self, terminal: u32) -> bool {
        self.channels.contains_key(&terminal)
    }

    /// The terminals mapped.
    pub(super) fn mapped(&self) -> impl Iterator<Item = u32> + '_ {
        self.channels.keys().copied()
    }
}

/// What the shared spaces hold (29.12's Sharing list), for a teammate's copies.
pub(super) struct Scope {
    /// The shared spaces, without their environment.
    spaces: Vec<Space>,
    /// Their projects and groups, by id.
    projects: HashSet<String>,
}

impl Scope {
    /// The spaces of `all` whose ids are in `shared`.
    pub(super) fn new(all: &[Space], shared: &[String]) -> Self {
        let spaces: Vec<Space> = (all.iter())
            .filter(|space| shared.contains(&space.id))
            .map(|space| Space {
                env: Default::default(),
                ..space.clone()
            })
            .collect();
        let projects = (spaces.iter()).flat_map(|space| space.projects.iter().cloned());
        Self {
            projects: projects.collect(),
            spaces,
        }
    }

    /// Whether `project` (a group's repository by its group) is in a shared space.
    pub(super) fn holds(&self, project: &Project) -> bool {
        self.holds_id(&project.id, project.parent.as_deref())
    }

    /// Whether the project `id` of the group `parent`, if any, is in a shared space.
    fn holds_id(&self, id: &str, parent: Option<&str>) -> bool {
        self.projects.contains(parent.unwrap_or(id))
    }

    /// The first shared space, a teammate's selected one when it joins (the orchestrator's
    /// default for 29.13).
    #[cfg(unix)]
    pub(super) fn first(&self) -> Option<String> {
        self.spaces.first().map(|space| space.id.clone())
    }

    /// Whether the space `id` is shared.
    #[cfg(unix)]
    pub(super) fn has_space(&self, id: &str) -> bool {
        self.spaces.iter().any(|space| space.id == id)
    }
}

/// A project as a session was sent it: its group, and its worktrees without their status.
#[derive(Debug, PartialEq)]
pub(super) struct Sent {
    parent: Option<String>,
    worktrees: Vec<Worktree>,
}

/// One app connection's session.
pub(super) struct Session {
    pub(super) id: u64,
    pub(super) who: Who,
    /// The app launch's id (26.15): a new connection of the same person with it takes over.
    pub(super) app_id: Option<String>,
    /// How long the terminals are kept once it drops without `bye {end: true}`; `None`: they end
    /// with it (#18). A teammate's keeps nothing: the keep time is the owner's (spike §4).
    pub(super) keep: Option<Duration>,
    /// Woken to close this connection: a takeover, a cap, or the Sharing list.
    pub(super) close: Arc<Notify>,
    control: mpsc::UnboundedSender<Frame>,
    /// Where its terminals' output goes ([`crate::terminal::Output`]).
    pub(super) terminal: mpsc::UnboundedSender<Frame>,
    channels: Mutex<Channels>,
    /// The worktree of its files panel, while one is watched.
    pub(super) watching: tokio::sync::Mutex<Option<Watching>>,
    /// The timeline its app shows (37.8), while it does.
    timeline: Mutex<View>,
    /// The task that sends it `resources` while its app shows them (37.7).
    resources: Mutex<Option<JoinHandle<()>>>,
    /// The terminal (by the service's id) in view in its focused window; 0 when none.
    watched: AtomicU32,
    /// Its searches: one at a time (R32.2.7).
    pub(super) searches: Turns,
    /// Its `get_moved`s (37.16): the newest is answered, none once it ended.
    pub(super) moves: Turns,
    /// Its `measure_worktrees` (38.13): the newest is the one answered.
    pub(super) measures: Turns,
    /// Whether its window is visible (`view`).
    pub(super) visible: tokio::sync::watch::Sender<bool>,
    /// Its "Alert me for: every shared agent" (`alert_for`, 29.16); false at first.
    every: AtomicBool,
    /// The sessions list it has, so an unchanged one is not sent again.
    listed: Mutex<Option<Control>>,
    /// The scripts it has (23.4), so a change to them is sent unasked.
    scripted: Mutex<Option<Control>>,
    /// Each project's worktrees as last sent to it (without status).
    worktrees_sent: Mutex<HashMap<String, Sent>>,
    /// A teammate's selected space; the owner's is the service's current one.
    space: Mutex<Option<String>>,
    /// A teammate's work in flight (29.13b): at most [`IN_FLIGHT`] of its requests at once.
    work: Work,
    /// The terminals it watches (29.14a), by its channel, and what of each its queue holds.
    pub(super) spectating: Arc<Watched>,
    /// The `terminals` it was last told (29.14a): none at first.
    terminals_told: Mutex<Vec<hive_protocol::multiplayer::SharedTerminal>>,
}

/// The terminals a session watches without driving (29.14a), by the channel it knows each by,
/// each with the bytes of its output the session's queue holds unwritten: added as they are
/// queued ([`crate::terminal::Watcher`]), taken off as its writer writes them. A watch is never a
/// [`Channels`] mapping: the terminal stays its driver's to attach and type in. A terminal
/// unwatched keeps its count while its queue still holds some of it, and a new watch of it
/// starts from there, so watching it again and again never queues more than one window.
///
/// It also counts down what its queue holds of each terminal it drives (32.8p), by the channel
/// it knows it by: the count that paces that terminal's PTY ([`crate::terminal::Queue`]).
#[derive(Default)]
pub(super) struct Watched {
    watches: Mutex<HashMap<u32, Watch>>,
    /// The terminals it drives, by channel: the terminal's id and its output's count.
    driven: Mutex<HashMap<u32, (u32, crate::terminal::Queue)>>,
}

/// One channel's watch: the terminal, what of it is queued, and whether it is still watched (or
/// only counted down until its queue is written).
struct Watch {
    terminal: u32,
    queued: Arc<std::sync::atomic::AtomicUsize>,
    watching: bool,
    /// Whether it is the session's own terminal (its opener's channel), watched while another
    /// app drives it (29.14b): never a watch of the others' sort, since the channel stays the
    /// opener's mapping.
    own: bool,
    /// The terminal's output, pumped again once its queue is written: what it held back while
    /// the queue held some goes out then.
    output: Option<crate::terminal::Output>,
}

impl Watched {
    /// `channel` watches `terminal` from now on: counting what its queue holds of it, from what
    /// it still holds of an earlier watch.
    pub(super) fn start(
        &self,
        channel: u32,
        (terminal, output): (u32, Option<crate::terminal::Output>),
    ) -> Arc<std::sync::atomic::AtomicUsize> {
        let mut watches = lock(&self.watches);
        let earlier = watches.values().find(|w| w.terminal == terminal);
        let queued = earlier.map(|w| w.queued.clone()).unwrap_or_default();
        let watch = Watch {
            terminal,
            queued: queued.clone(),
            watching: true,
            own: false,
            output,
        };
        watches.insert(channel, watch);
        queued
    }

    /// The session's own terminal `terminal`, on its `channel`, watched while another app drives
    /// it (29.14b): counting what its queue holds of it, as a watch does, from what it already
    /// counts there.
    pub(super) fn own(
        &self,
        channel: u32,
        (terminal, output): (u32, crate::terminal::Output),
    ) -> Arc<std::sync::atomic::AtomicUsize> {
        let mut watches = lock(&self.watches);
        let earlier = watches.get(&channel).filter(|w| w.terminal == terminal);
        let queued = earlier.map(|w| w.queued.clone()).unwrap_or_default();
        let watch = Watch {
            terminal,
            queued: queued.clone(),
            watching: true,
            own: true,
            output: Some(output),
        };
        watches.insert(channel, watch);
        queued
    }

    /// Its own terminal on `channel` is no longer only watched (29.14b): it drives it again, or
    /// it is gone. What its queue still holds stays counted until written.
    pub(super) fn disown(&self, channel: u32) {
        let mut watches = lock(&self.watches);
        if let Some(watch) = watches.get_mut(&channel).filter(|w| w.own) {
            watch.watching = false;
            watch.own = false;
            if watch.queued.load(Ordering::Relaxed) == 0 {
                watches.remove(&channel);
            }
        }
    }

    /// The channels of its own terminals it only watches (29.14b), with their terminals.
    pub(super) fn owned(&self) -> Vec<(u32, u32)> {
        let watches = lock(&self.watches);
        let own = watches.iter().filter(|(_, w)| w.watching && w.own);
        own.map(|(channel, w)| (*channel, w.terminal)).collect()
    }

    /// Stops watching `channel`'s terminal: which one, `None` when none was. What its queue
    /// still holds stays counted until written.
    pub(super) fn stop(&self, channel: u32) -> Option<u32> {
        let mut watches = lock(&self.watches);
        let watch = watches.get_mut(&channel).filter(|w| w.watching && !w.own)?;
        watch.watching = false;
        let terminal = watch.terminal;
        if watch.queued.load(Ordering::Relaxed) == 0 {
            watches.remove(&channel);
        }
        Some(terminal)
    }

    /// The terminal `channel` watches.
    pub(super) fn terminal(&self, channel: u32) -> Option<u32> {
        let watches = lock(&self.watches);
        watches
            .get(&channel)
            .filter(|w| w.watching && !w.own)
            .map(|w| w.terminal)
    }

    /// Whether `channel` names a watched terminal.
    pub(super) fn watches(&self, channel: u32) -> bool {
        self.terminal(channel).is_some()
    }

    /// Whether `channel` is a watch's, or an earlier one's whose output its queue still holds:
    /// not to be given to another watch, whose count it would take.
    pub(super) fn holds(&self, channel: u32) -> bool {
        lock(&self.watches).contains_key(&channel)
    }

    /// The channel `terminal` is watched on.
    pub(super) fn channel_of(&self, terminal: u32) -> Option<u32> {
        let watches = lock(&self.watches);
        let watching = watches
            .iter()
            .find(|(_, w)| w.watching && !w.own && w.terminal == terminal);
        watching.map(|(channel, _)| *channel)
    }

    /// The channels watched.
    pub(super) fn channels(&self) -> Vec<u32> {
        let watches = lock(&self.watches);
        watches
            .iter()
            .filter(|(_, w)| w.watching && !w.own)
            .map(|(channel, _)| *channel)
            .collect()
    }

    /// Its writer wrote `bytes` of `channel`'s output; a channel no longer watched is forgotten
    /// once it is all written.
    /// A terminal whose queue is all written is pumped again, watched on this channel or not.
    /// One it drives on `channel` is told too ([`crate::terminal::Queue::written`]).
    pub(super) fn written(&self, channel: u32, bytes: usize) {
        let driven = lock(&self.driven).get(&channel).map(|(_, q)| q.clone());
        if let Some(queue) = driven {
            queue.written(bytes);
        }
        let mut watches = lock(&self.watches);
        let Some(watch) = watches.get(&channel) else {
            return;
        };
        let less = |n: usize| Some(n.saturating_sub(bytes));
        let _ = watch
            .queued
            .try_update(Ordering::Relaxed, Ordering::Relaxed, less);
        if watch.queued.load(Ordering::Relaxed) != 0 {
            return;
        }
        // Live or not: a later watch of the terminal shares this count, and holds nothing back
        // once it is written.
        let output = watch.output.clone();
        if !watch.watching {
            watches.remove(&channel);
        }
        drop(watches);
        if let Some(output) = output {
            output.drained();
        }
    }

    /// It drives `terminal` on `channel` from now on, its queue holding what `queue` counts of
    /// that terminal's output.
    pub(super) fn drive(&self, channel: u32, (terminal, queue): (u32, crate::terminal::Queue)) {
        lock(&self.driven).insert(channel, (terminal, queue));
    }

    /// `terminal` ended: nothing more of it is counted.
    pub(super) fn forget(&self, terminal: u32) {
        lock(&self.driven).retain(|_, (t, _)| *t != terminal);
    }
}

/// The most requests of a teammate's at work at once (29.13b): past it, `busy`.
#[cfg(unix)]
pub const IN_FLIGHT: usize = 16;

/// The requests of one kind of which only the newest is worth its answer.
#[derive(Default)]
pub(super) struct Turns(AtomicU64);

impl Turns {
    /// The turn of one asked now, which replaces the one before.
    pub(super) fn next(&self) -> u64 {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Whether the one of `turn` ([`Turns::next`]) is still the newest.
    pub(super) fn latest(&self, turn: u64) -> bool {
        self.0.load(Ordering::SeqCst) == turn
    }
}

/// A teammate's requests at work: the permits they hold and the tasks they run (aborted when the
/// session ends).
#[derive(Default)]
struct Work {
    permits: Option<Arc<tokio::sync::Semaphore>>,
    /// The permits of the request being handled (its place, and its person's git budget's when
    /// it runs git, 29.18), for the task it starts.
    held: Mutex<Vec<tokio::sync::OwnedSemaphorePermit>>,
    tasks: Mutex<Vec<tokio::task::AbortHandle>>,
}

impl Session {
    pub(super) fn new(
        id: u64,
        who: Who,
        (app_id, keep): (Option<String>, Option<Duration>),
        space: Option<String>,
        control: mpsc::UnboundedSender<Frame>,
        terminal: mpsc::UnboundedSender<Frame>,
    ) -> Self {
        Self {
            id,
            who,
            app_id,
            keep,
            close: Arc::default(),
            control,
            terminal,
            channels: Mutex::default(),
            watching: tokio::sync::Mutex::new(None),
            timeline: Mutex::default(),
            resources: Mutex::default(),
            watched: AtomicU32::new(0),
            searches: Turns::default(),
            moves: Turns::default(),
            measures: Turns::default(),
            visible: tokio::sync::watch::Sender::new(true),
            every: AtomicBool::new(false),
            listed: Mutex::default(),
            scripted: Mutex::default(),
            worktrees_sent: Mutex::default(),
            space: Mutex::new(space),
            work: Work::default(),
            spectating: Arc::default(),
            terminals_told: Mutex::default(),
        }
    }

    /// The timeline its app shows (37.8).
    pub(super) fn timeline(&self) -> MutexGuard<'_, View> {
        lock(&self.timeline)
    }

    /// `task` sends it `resources` from now on, none without it (37.7): the one before ends.
    pub(super) fn watch_resources(&self, task: Option<JoinHandle<()>>) {
        let before = std::mem::replace(&mut *lock(&self.resources), task);
        if let Some(before) = before {
            before.abort();
        }
    }

    /// The task that sends it `resources`, taken: the caller ends it.
    pub(super) fn take_resources(&self) -> Option<JoinHandle<()>> {
        lock(&self.resources).take()
    }

    /// The same session, closed by `close` (a teammate's seat's, 29.12).
    #[cfg(unix)]
    pub(super) fn closed_by(mut self, close: Arc<Notify>) -> Self {
        self.close = close;
        self
    }

    /// The same session, with at most `requests` at work at once (a teammate's, [`IN_FLIGHT`]).
    #[cfg(unix)]
    pub(super) fn bounded(mut self, requests: usize) -> Self {
        self.work.permits = Some(Arc::new(tokio::sync::Semaphore::new(requests)));
        self
    }

    /// Takes a place for one more request at work: false when it has [`IN_FLIGHT`] already.
    /// Unbounded (the owner's), always true. The place is held by the task the request starts
    /// ([`Session::spawn`]), else given back by [`Session::done`].
    #[cfg(unix)]
    pub(super) fn begin(&self) -> bool {
        let Some(permits) = &self.work.permits else {
            return true;
        };
        let permit = permits.clone().try_acquire_owned();
        let taken = permit.is_ok();
        *lock(&self.work.held) = permit.into_iter().collect();
        taken
    }

    /// The request handled also holds `permit` (its person's git budget's, 29.18) until it is
    /// done, or the task it starts ends.
    #[cfg(unix)]
    pub(super) fn hold(&self, permit: tokio::sync::OwnedSemaphorePermit) {
        lock(&self.work.held).push(permit);
    }

    /// The places the request handled holds, for the work it starts to hold until it ends
    /// (none: an owner's, or a request that holds none).
    pub(super) fn take_held(&self) -> Vec<tokio::sync::OwnedSemaphorePermit> {
        std::mem::take(&mut *lock(&self.work.held))
    }

    /// The request handled started no task: its place is given back.
    #[cfg(unix)]
    pub(super) fn done(&self) {
        lock(&self.work.held).clear();
    }

    /// Runs `work`, a request's, as a task: holding the request's place; a bounded session's
    /// is aborted when the session ends ([`Session::stop_work`]).
    pub(super) fn spawn<F>(&self, work: F) -> tokio::task::JoinHandle<()>
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        let permit = self.take_held();
        let task = tokio::spawn(async move {
            let _permit = permit;
            work.await;
        });
        if self.work.permits.is_some() {
            let mut tasks = lock(&self.work.tasks);
            tasks.retain(|task| !task.is_finished());
            tasks.push(task.abort_handle());
        }
        task
    }

    /// Ends the work its requests left running or waiting (its session ended).
    pub(super) fn stop_work(&self) {
        self.moves.next();
        self.measures.next();
        for task in lock(&self.work.tasks).drain(..) {
            task.abort();
        }
    }

    /// Whose app it is (36.9).
    pub(super) fn person(&self) -> crate::reminders::Who {
        self.who.as_ref().map(|guest| guest.name.clone())
    }

    pub(super) fn owner(&self) -> bool {
        self.who.is_none()
    }

    #[cfg(unix)]
    pub(super) fn guest(&self) -> Option<&Guest> {
        self.who.as_ref()
    }

    pub(super) fn channels(&self) -> MutexGuard<'_, Channels> {
        lock(&self.channels)
    }

    /// The terminal its `channel` names ([`Channels::terminal`]).
    pub(super) fn terminal_of(&self, channel: u32) -> Option<u32> {
        self.channels().terminal(channel, self.owner())
    }

    pub(super) fn listed(&self) -> MutexGuard<'_, Option<Control>> {
        lock(&self.listed)
    }

    pub(super) fn scripted(&self) -> MutexGuard<'_, Option<Control>> {
        lock(&self.scripted)
    }

    pub(super) fn worktrees_sent(&self) -> MutexGuard<'_, HashMap<String, Sent>> {
        lock(&self.worktrees_sent)
    }

    /// A teammate's selected space (29.13b: its own, among the shared ones); `None` for the
    /// owner's, whose is the service's current one.
    pub(super) fn space(&self) -> Option<String> {
        lock(&self.space).clone()
    }

    /// A teammate's `select_space`: its own selected space from now on, never the owner's.
    #[cfg(unix)]
    pub(super) fn select(&self, space: &str) {
        *lock(&self.space) = Some(space.to_owned());
    }

    /// The terminal in view in its focused window (`view`, by the service's id), 0 for none.
    pub(super) fn watched(&self) -> u32 {
        self.watched.load(Ordering::Relaxed)
    }

    pub(super) fn watch(&self, terminal: u32) {
        self.watched.store(terminal, Ordering::Relaxed);
    }

    /// Whether its app is alerted for every shared agent (`alert_for`, 29.16).
    pub(super) fn every(&self) -> bool {
        self.every.load(Ordering::Relaxed)
    }

    /// Its `alert_for {every}`: whether it changed.
    pub(super) fn alert_for(&self, every: bool) -> bool {
        self.every.swap(every, Ordering::Relaxed) != every
    }

    /// What it may see of `projects`: every one for the owner's, the shared spaces' for a
    /// teammate's (`scope`; none without it).
    pub(super) fn view<'a>(
        &self,
        projects: &'a [Project],
        scope: Option<&Scope>,
    ) -> Vec<&'a Project> {
        match (&self.who, scope) {
            (None, _) => projects.iter().collect(),
            (Some(_), Some(scope)) => projects.iter().filter(|p| scope.holds(p)).collect(),
            (Some(_), None) => Vec::new(),
        }
    }

    /// Whether it has `projects`, no others, with these worktrees.
    pub(super) fn known(&self, projects: &[&Project]) -> bool {
        let sent = self.worktrees_sent();
        sent.len() == projects.len()
            && (projects.iter())
                .all(|p| sent.get(&p.id).map(|s| &s.worktrees) == Some(&p.worktrees))
    }

    /// Notes the projects `message` gives it, their worktrees without their status (as git's
    /// registry lists them).
    fn remember(&self, message: &Control) {
        let worktrees = |project: &Project| {
            let bare = |w: &Worktree| Worktree {
                status: None,
                ..w.clone()
            };
            Sent {
                parent: project.parent.clone(),
                worktrees: project.worktrees.iter().map(bare).collect(),
            }
        };
        let mut sent = self.worktrees_sent();
        match message {
            Control::Projects { projects } => {
                sent.clear();
                for project in projects {
                    sent.insert(project.id.clone(), worktrees(project));
                }
            }
            Control::ProjectAdded { project }
            | Control::ProjectCreated { project, .. }
            | Control::WorktreeCreated { project, .. }
            | Control::WorktreeRemoved { project, .. }
            | Control::WorktreeRenamed { project, .. }
            | Control::BroughtBack { project, .. } => {
                sent.insert(project.id.clone(), worktrees(project));
            }
            Control::ProjectRemoved { id } => {
                sent.remove(id);
            }
            _ => {}
        }
    }

    /// Whether it was sent the worktree `path`, of a project `scope` still holds when given.
    pub(super) fn sees(&self, path: &str, scope: Option<&Scope>) -> bool {
        let sent = self.worktrees_sent();
        let held = |id: &String, sent: &Sent| {
            scope.is_none_or(|scope| scope.holds_id(id, sent.parent.as_deref()))
        };
        (sent.iter()).any(|(id, s)| held(id, s) && s.worktrees.iter().any(|w| w.path == path))
    }

    /// Whether `terminals` is news to it (not what it was last told, none at first); noted as
    /// told when it is.
    pub(super) fn tell_terminals(
        &self,
        terminals: &[hive_protocol::multiplayer::SharedTerminal],
    ) -> bool {
        let mut told = lock(&self.terminals_told);
        let news = told.as_slice() != terminals;
        if news {
            *told = terminals.to_vec();
        }
        news
    }

    /// Notes it was sent the worktree `path` (a test's shortcut for a `projects` it was sent).
    #[cfg(all(test, unix))]
    pub(super) fn sent_worktree(&self, path: &str) {
        let worktree = Worktree {
            id: path.into(),
            name: path.into(),
            path: path.into(),
            branch: None,
            main: true,
            claude: false,
            status: None,
            review_of: None,
        };
        let sent = Sent {
            parent: None,
            worktrees: vec![worktree],
        };
        self.worktrees_sent().insert(path.into(), sent);
    }

    /// Whether it was sent the worktree `path` (29.14a: a terminal it may watch is in one).
    pub(super) fn sees_worktree(&self, path: &str) -> bool {
        self.sees(path, None)
    }

    /// Whether it was sent the project `id`, of a shared space (`scope`).
    fn knows(&self, id: &str, scope: &Scope) -> bool {
        let sent = self.worktrees_sent();
        sent.get(id)
            .is_some_and(|sent| scope.holds_id(id, sent.parent.as_deref()))
    }

    /// What a teammate's session gets of `message` ([`roles::audience`]) on `channel`, filtered
    /// to `scope` (every kind but [`Audience::Pass`] needs it); `None` for nothing.
    fn for_guest(&self, channel: u32, message: &Control, scope: Option<&Scope>) -> Option<Control> {
        let Some(scope) = scope else {
            return (roles::audience(message) == Audience::Pass).then(|| message.clone());
        };
        let shown = match (roles::audience(message), message) {
            (Audience::Pass, _) => message.clone(),
            (Audience::Spaces, _) => Control::Spaces {
                spaces: scope.spaces.clone(),
                current: self.space().unwrap_or_default(),
            },
            (Audience::Projects, Control::Projects { projects }) => Control::Projects {
                projects: projects
                    .iter()
                    .filter(|p| scope.holds(p))
                    .cloned()
                    .collect(),
            },
            (Audience::Status | Audience::Worktree, message) => match worktree_of(message) {
                Some(path) if self.sees(path, Some(scope)) => message.clone(),
                _ => return None,
            },
            (Audience::Terminal, _) if channel != 0 => message.clone(),
            (Audience::Quiet, _) if channel != 0 => quiet(message),
            (Audience::Project, message) => match project_of(message) {
                Some(project) if scope.holds(project) => message.clone(),
                _ => return None,
            },
            (Audience::ProjectId, message) => match project_id_of(message) {
                Some(id) if self.knows(id, scope) => message.clone(),
                _ => return None,
            },
            (
                Audience::Sessions,
                Control::Sessions {
                    sessions,
                    error,
                    truncated,
                },
            ) => {
                let shown = sessions.iter().filter(|s| self.knows(&s.project, scope));
                let bare = |session: &hive_protocol::Session| hive_protocol::Session {
                    log: String::new(),
                    config_dir: None,
                    resume_command: None,
                    ..session.clone()
                };
                Control::Sessions {
                    sessions: shown.map(bare).collect(),
                    error: error.clone(),
                    truncated: *truncated,
                }
            }
            (Audience::Terminals, Control::Terminals { terminals }) => Control::Terminals {
                terminals: (terminals.iter())
                    .filter(|t| (t.worktree.as_deref()).is_some_and(|w| self.sees(w, Some(scope))))
                    .cloned()
                    .collect(),
            },
            (
                Audience::SessionFiles,
                Control::SessionFiles {
                    id,
                    files,
                    truncated,
                },
            ) => Control::SessionFiles {
                id: id.clone(),
                files: (files.iter())
                    .filter(|file| self.sees(&file.worktree, Some(scope)))
                    .cloned()
                    .collect(),
                truncated: *truncated,
            },
            _ => return None,
        };
        Some(shown)
    }

    /// Queues `message` on its own `channel` (a reply to a request of its, or 0): as it is for
    /// the owner's, as [`Session::for_guest`] lets it for a teammate's.
    pub(super) fn reply(&self, channel: u32, message: &Control, scope: Option<&Scope>) {
        let shown = match &self.who {
            None => Cow::Borrowed(message),
            Some(_) => match self.for_guest(channel, message, scope) {
                Some(shown) => Cow::Owned(shown),
                None => return,
            },
        };
        self.remember(&shown);
        let _ = self.control.send(Frame::control(channel, &shown));
    }

    /// Queues a frame already on its own channel (a `read_file`'s bytes, 24.2).
    pub(super) fn frame(&self, frame: Frame) {
        let _ = self.control.send(frame);
    }

    /// Queues `message` of the service's `terminal` (0: of the service), on the channel it knows
    /// the terminal by; nothing when it does not know it. An owner's also gets a terminal no
    /// session has (not in `taken`) by its id: a kept one, before an app attaches it; never
    /// another app's (the orchestrator's default until 29.14).
    pub(super) fn deliver(
        &self,
        terminal: u32,
        message: &Control,
        (scope, taken): (Option<&Scope>, &HashSet<u32>),
    ) {
        if let Some(channel) = self.channel_for(terminal, taken) {
            match self.who {
                None => self.reply(channel, message, scope),
                Some(_) => self.reply(channel, &unmarked(message), scope),
            }
        }
    }

    /// The channel it gets the messages of the service's `terminal` on (0: the service's own):
    /// its own, then one it watches (29.14a), then, for an owner's, the terminal's id when no
    /// session has it (not in `taken`); `None` when it gets none of them.
    pub(super) fn channel_for(&self, terminal: u32, taken: &HashSet<u32>) -> Option<u32> {
        if terminal == 0 {
            return Some(0);
        }
        let fallback = self.owner() && !taken.contains(&terminal);
        let mapped = self.channels().channel(terminal, false);
        let watched = || self.spectating.channel_of(terminal);
        mapped
            .or_else(watched)
            .or_else(|| self.channels().channel(terminal, fallback))
    }
}

/// The worktree a message of [`Audience::Status`] or [`Audience::Worktree`] is of.
fn worktree_of(message: &Control) -> Option<&str> {
    match message {
        Control::WorktreeStatus { path, .. }
        | Control::Files { path, .. }
        | Control::Changes { path, .. }
        | Control::Commits { path, .. }
        | Control::Comments { path, .. }
        | Control::Scripts { path, .. }
        | Control::RemoveWorktreeFailed { path, .. }
        | Control::RenameWorktreeFailed { path, .. }
        | Control::BringBackPlan { path, .. }
        | Control::BringBackFailed { path, .. } => Some(path),
        Control::LineAuthor { worktree, .. }
        | Control::SearchResults { worktree, .. }
        | Control::File { worktree, .. }
        | Control::Table { worktree, .. }
        | Control::TableEdited { worktree, .. }
        | Control::FileSaved { worktree, .. }
        | Control::SaveFailed { worktree, .. }
        | Control::FileCreated { worktree, .. }
        | Control::FileRenamed { worktree, .. }
        | Control::FolderCreated { worktree, .. }
        | Control::FileDeleted { worktree, .. }
        | Control::FileOpFailed { worktree, .. }
        | Control::GitDone { worktree, .. }
        | Control::GitFailed { worktree, .. }
        | Control::PullEnded { worktree, .. } => Some(worktree),
        Control::TerminalPaths { worktree, .. } => worktree.as_deref(),
        _ => None,
    }
}

/// The project a message of [`Audience::Project`] carries.
fn project_of(message: &Control) -> Option<&Project> {
    match message {
        Control::WorktreeCreated { project, .. }
        | Control::WorktreeRemoved { project, .. }
        | Control::WorktreeRenamed { project, .. }
        | Control::BroughtBack { project, .. }
        | Control::ProjectAdded { project }
        | Control::ProjectCreated { project, .. } => Some(project),
        _ => None,
    }
}

/// The project id a message of [`Audience::ProjectId`] names.
fn project_id_of(message: &Control) -> Option<&str> {
    match message {
        Control::Branches { project, .. }
        | Control::WorktreeNameValidated { project, .. }
        | Control::CreateWorktreeFailed { project, .. }
        | Control::Pulls { project, .. }
        | Control::Pull { project, .. }
        | Control::PullThreads { project, .. }
        | Control::PullFailed { project, .. }
        | Control::Runs { project, .. }
        | Control::Run { project, .. }
        | Control::JobLog { project, .. } => Some(project),
        Control::ProjectRemoved { id } => Some(id),
        _ => None,
    }
}

/// `message` without a diff's seen marks: a `changes` sent to every session carries someone
/// else's (a reply carries the asker's own, 29.17).
fn unmarked(message: &Control) -> Cow<'_, Control> {
    let Control::Changes {
        path,
        base,
        branch,
        base_error,
        files,
        added,
        removed,
        error,
        turns,
        seen_by: _,
        not_marked: _,
    } = message
    else {
        return Cow::Borrowed(message);
    };
    let unseen = |file: &hive_protocol::ChangedFile| hive_protocol::ChangedFile {
        seen: None,
        since_seen: false,
        ..file.clone()
    };
    Cow::Owned(Control::Changes {
        path: path.clone(),
        base: base.clone(),
        branch: branch.clone(),
        base_error: base_error.clone(),
        files: files.iter().map(unseen).collect(),
        added: *added,
        removed: *removed,
        error: error.clone(),
        turns: turns.clone(),
        seen_by: Vec::new(),
        not_marked: None,
    })
}

/// A teammate's copy of a terminal's own notification: never an OS notification (`notify`
/// false; an agent's alerts are each session's own, 29.16).
fn quiet(message: &Control) -> Control {
    let mut message = message.clone();
    if let Control::TerminalNotification { notify, .. } = &mut message {
        *notify = false;
    }
    message
}

/// Counts what a teammate's app sends (D29.10): more than [`RATE`] control or data frames, or
/// [`RATE_BYTES`] bytes of any frames, in [`RATE_WINDOW`] drops it.
#[cfg(unix)]
#[derive(Default)]
pub(super) struct Rate {
    since: Option<Instant>,
    frames: usize,
    bytes: usize,
}

#[cfg(unix)]
impl Rate {
    /// Counts `frame`, read at `now`: why the session is dropped, when it went past a cap.
    pub(super) fn count(&mut self, now: Instant, frame: &Frame) -> Result<(), String> {
        let fresh = self
            .since
            .is_none_or(|since| now.saturating_duration_since(since) >= RATE_WINDOW);
        if fresh {
            *self = Self {
                since: Some(now),
                ..Self::default()
            };
        }
        self.frames += usize::from(frame.kind != FrameType::Terminal);
        self.bytes = self.bytes.saturating_add(frame.payload.len());
        if self.frames > RATE {
            return Err(format!("sent more than {RATE} messages in a second"));
        }
        if self.bytes > RATE_BYTES {
            return Err(format!(
                "sent more than {} MiB in a second",
                RATE_BYTES >> 20
            ));
        }
        Ok(())
    }
}

/// The most a session's app may leave unread (D29.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Cap {
    pub(super) frames: usize,
    pub(super) bytes: usize,
}

/// A teammate's: [`QUEUE_FRAMES`] and [`QUEUE_BYTES`].
#[cfg(unix)]
pub(super) const GUEST_CAP: Cap = Cap {
    frames: QUEUE_FRAMES,
    bytes: QUEUE_BYTES,
};

impl Cap {
    /// Why `frames` holding `bytes` waiting are past it.
    pub(super) fn over(self, frames: usize, bytes: usize) -> Option<String> {
        if frames > self.frames {
            return Some(format!("left more than {} messages unread", self.frames));
        }
        (bytes > self.bytes).then(|| format!("left more than {} MiB unread", self.bytes >> 20))
    }
}

/// The sessions by id, in the order they came.
#[derive(Default)]
pub(super) struct Sessions(Mutex<Vec<Arc<Session>>>);

impl Sessions {
    pub(super) fn lock(&self) -> MutexGuard<'_, Vec<Arc<Session>>> {
        lock(&self.0)
    }

    /// A copy of the list, so nothing holds its lock while sending.
    pub(super) fn all(&self) -> Vec<Arc<Session>> {
        self.lock().clone()
    }

    /// Takes `session` out; false when it was not there (taken over meanwhile).
    pub(super) fn remove(&self, session: &Session) -> bool {
        self.remove_id(session.id)
    }

    /// Takes the session `id` out; false when it was not there.
    pub(super) fn remove_id(&self, id: u64) -> bool {
        let mut sessions = self.lock();
        let before = sessions.len();
        sessions.retain(|s| s.id != id);
        sessions.len() != before
    }
}

#[cfg(test)]
mod tests;

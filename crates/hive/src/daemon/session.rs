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
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hive_protocol::{Control, Frame, FrameType, Guest, Project, Space, Worktree};
use tokio::sync::{Notify, mpsc};

use super::Watching;
use super::roles::{self, Audience};

/// The most frames waiting to be written to a teammate's app (D29.10, as the app's own
/// `QUEUE_FRAMES`, 26.19).
pub const QUEUE_FRAMES: usize = 1024;
/// The most bytes waiting to be written to a teammate's app (D29.10).
pub const QUEUE_BYTES: usize = 64 << 20;
/// The most control and data frames a teammate's app sends in [`RATE_WINDOW`] (D29.10).
pub const RATE: usize = 1000;
/// The most bytes a teammate's app sends in [`RATE_WINDOW`] (D29.10).
pub const RATE_BYTES: usize = 16 << 20;
const RATE_WINDOW: Duration = Duration::from_secs(1);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whose app a session is.
pub(super) enum Who {
    /// The owner's, on the owner's own `0600` socket.
    Owner,
    /// A teammate's, on the shared socket (29.12): who the kernel says they are.
    Guest(Guest),
}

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

    /// The session's channel for `terminal`: the one mapped; for an owner's, the id itself when
    /// the session does not use that number for another terminal.
    pub(super) fn channel(&self, terminal: u32, owner: bool) -> Option<u32> {
        match self.channels.get(&terminal) {
            Some(channel) => Some(*channel),
            None => (owner && !self.terminals.contains_key(&terminal)).then_some(terminal),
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
        self.projects
            .contains(project.parent.as_ref().unwrap_or(&project.id))
    }

    /// The first shared space, a teammate's selected one when it joins (the orchestrator's
    /// default for 29.13).
    pub(super) fn first(&self) -> Option<String> {
        self.spaces.first().map(|space| space.id.clone())
    }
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
    /// The terminal (by the service's id) in view in its focused window; 0 when none.
    watched: AtomicU32,
    /// Whether its window is visible (`view`).
    pub(super) visible: AtomicBool,
    /// The sessions list it has, so an unchanged one is not sent again.
    listed: Mutex<Option<Control>>,
    /// The scripts it has (23.4), so a change to them is sent unasked.
    scripted: Mutex<Option<Control>>,
    /// Each project's worktrees as last sent to it (without status).
    worktrees_sent: Mutex<HashMap<String, Vec<Worktree>>>,
    /// A teammate's selected space; the owner's is the service's current one.
    space: Option<String>,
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
            watched: AtomicU32::new(0),
            visible: AtomicBool::new(true),
            listed: Mutex::default(),
            scripted: Mutex::default(),
            worktrees_sent: Mutex::default(),
            space,
        }
    }

    /// The same session, closed by `close` (a teammate's seat's, 29.12).
    pub(super) fn closed_by(mut self, close: Arc<Notify>) -> Self {
        self.close = close;
        self
    }

    pub(super) fn owner(&self) -> bool {
        matches!(self.who, Who::Owner)
    }

    pub(super) fn guest(&self) -> Option<&Guest> {
        match &self.who {
            Who::Owner => None,
            Who::Guest(guest) => Some(guest),
        }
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

    pub(super) fn worktrees_sent(&self) -> MutexGuard<'_, HashMap<String, Vec<Worktree>>> {
        lock(&self.worktrees_sent)
    }

    /// The terminal in view in its focused window (`view`, by the service's id), 0 for none.
    pub(super) fn watched(&self) -> u32 {
        self.watched.load(Ordering::Relaxed)
    }

    pub(super) fn watch(&self, terminal: u32) {
        self.watched.store(terminal, Ordering::Relaxed);
    }

    /// What it may see of `projects`: every one for the owner's, the shared spaces' for a
    /// teammate's (`scope`; none without it).
    pub(super) fn view<'a>(
        &self,
        projects: &'a [Project],
        scope: Option<&Scope>,
    ) -> Vec<&'a Project> {
        match (&self.who, scope) {
            (Who::Owner, _) => projects.iter().collect(),
            (Who::Guest(_), Some(scope)) => projects.iter().filter(|p| scope.holds(p)).collect(),
            (Who::Guest(_), None) => Vec::new(),
        }
    }

    /// Whether it has `projects`, no others, with these worktrees.
    pub(super) fn known(&self, projects: &[&Project]) -> bool {
        let sent = self.worktrees_sent();
        sent.len() == projects.len()
            && (projects.iter()).all(|p| sent.get(&p.id) == Some(&p.worktrees))
    }

    /// Notes the projects `message` gives it, their worktrees without their status (as git's
    /// registry lists them).
    fn remember(&self, message: &Control) {
        let worktrees = |project: &Project| {
            let bare = |w: &Worktree| Worktree {
                status: None,
                ..w.clone()
            };
            project.worktrees.iter().map(bare).collect()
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

    /// Whether it was sent the worktree `path`.
    fn sees(&self, path: &str) -> bool {
        let sent = self.worktrees_sent();
        sent.values().flatten().any(|w| w.path == path)
    }

    /// What a teammate's session gets of `message` ([`roles::audience`]), filtered to `scope`
    /// (the spaces and projects need it); `None` for nothing.
    fn for_guest(&self, message: &Control, scope: Option<&Scope>) -> Option<Control> {
        let shown = match (roles::audience(message), message, scope) {
            (Audience::Pass, _, _) => message.clone(),
            (Audience::Spaces, _, Some(scope)) => Control::Spaces {
                spaces: scope.spaces.clone(),
                current: self.space.clone().unwrap_or_default(),
            },
            (Audience::Projects, Control::Projects { projects }, Some(scope)) => {
                let shared = projects.iter().filter(|p| scope.holds(p));
                Control::Projects {
                    projects: shared.cloned().collect(),
                }
            }
            (Audience::Status, Control::WorktreeStatus { path, .. }, _) if self.sees(path) => {
                message.clone()
            }
            _ => return None,
        };
        Some(shown)
    }

    /// Queues `message` on its own `channel` (a reply to a request of its, or 0): as it is for
    /// the owner's, as [`Session::for_guest`] lets it for a teammate's.
    pub(super) fn reply(&self, channel: u32, message: &Control, scope: Option<&Scope>) {
        let shown = match &self.who {
            Who::Owner => Cow::Borrowed(message),
            Who::Guest(_) => match self.for_guest(message, scope) {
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
    /// the terminal by; nothing when it does not know it.
    pub(super) fn deliver(&self, terminal: u32, message: &Control, scope: Option<&Scope>) {
        let channel = match terminal {
            0 => Some(0),
            terminal => self.channels().channel(terminal, self.owner()),
        };
        if let Some(channel) = channel {
            self.reply(channel, message, scope);
        }
    }
}

/// Counts what a teammate's app sends (D29.10): more than [`RATE`] control or data frames, or
/// [`RATE_BYTES`] bytes of any frames, in [`RATE_WINDOW`] drops it.
#[derive(Default)]
pub(super) struct Rate {
    since: Option<Instant>,
    frames: usize,
    bytes: usize,
}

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
        let mut sessions = self.lock();
        let before = sessions.len();
        sessions.retain(|s| s.id != session.id);
        sessions.len() != before
    }
}

#[cfg(test)]
mod tests;

//! PTY-backed terminals running fish. Pass-through only: no scrollback is kept here.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use bytes::Bytes;
use hive_protocol::Frame;
#[cfg(unix)]
use nix::sys::signal::{Signal, killpg};
#[cfg(unix)]
use nix::unistd::Pid;
/// What a terminal's output is read from.
#[cfg(unix)]
pub use pty_process::OwnedReadPty as Pty;
#[cfg(unix)]
use pty_process::{OwnedWritePty, Size};
#[cfg(unix)]
use tokio::io::AsyncWriteExt;
/// A terminal's shell, waited for by its pump.
#[cfg(unix)]
pub use tokio::process::Child;
use tokio::sync::{mpsc, watch};

use crate::fanout::{Fanout, Out, WINDOW};
#[cfg(unix)]
use crate::locale;
// The path of a PTY master's terminal end: macOS's own, in `macos.rs` (tested by the macOS CI).
#[cfg(target_os = "macos")]
use crate::macos::pts_name;
#[cfg(unix)]
use crate::procs;
use crate::ring::{RING, Ring};
use crate::watch::Watch;
#[cfg(windows)]
pub use crate::windows::terminal::{Child, Pty, end_sessions, spawn};

/// Time a terminal's processes get to exit after SIGHUP (Windows: its console closed) before
/// they are killed.
pub(crate) const GRACE: Duration = Duration::from_secs(2);

/// Time a terminal's processes get to be gone after the SIGKILL that ends the [`GRACE`]: the
/// kernel takes a moment, longer on a loaded machine.
#[cfg(unix)]
const KILL_WAIT: Duration = Duration::from_secs(1);

/// A running terminal, as kept in the service registry.
pub struct Terminal {
    /// Session id of the shell (it is the session leader, so this is also its pid).
    pub session: i32,
    /// Unhooked-`claude` detector for this terminal.
    pub watch: Watch,
    /// When the PTY last printed something (the silence rule of agent states).
    pub last_output: LastOutput,
    /// The Claude config folder its space gave it (6.14), where its agents' sessions are;
    /// `None` for the service's own.
    pub claude_dir: Option<String>,
}

pub enum Input {
    Data(Bytes),
    Resize { cols: u16, rows: u16 },
}

/// The most bytes typed or pasted into a terminal that its queue holds before they are written
/// to its PTY (Q17): one frame, [`hive_protocol::MAX_PAYLOAD`]. A program that does not read its
/// input never makes the service hold more; past it, input is refused ([`Typing::send`]), never
/// dropped silently.
pub const INPUT_CAP: usize = hive_protocol::MAX_PAYLOAD;

/// What each input queued costs besides its bytes (32.8p): a flood of tiny inputs is bounded
/// too. The queue holds [`INPUT_CAP`] and one input's cost, so one whole frame always fits it.
pub const INPUT_ENTRY: usize = 64;

/// What the app is told of input refused past [`INPUT_CAP`], shown in a toast.
pub const INPUT_REFUSED: &str = "Not sent to the terminal: its program has not read the 4 MiB \
    of input already waiting for it";

/// What a terminal's input queue and the task writing to its PTY share: what is queued (each
/// input's bytes and [`INPUT_ENTRY`]), and the size asked last, not applied yet. Resizes are not
/// queued: only the latest counts, applied as soon as the PTY is not being written to.
#[derive(Default)]
struct Shared {
    queued: AtomicUsize,
    size: std::sync::Mutex<Option<(u16, u16)>>,
    resized: tokio::sync::Notify,
}

impl Shared {
    fn size(&self) -> std::sync::MutexGuard<'_, Option<(u16, u16)>> {
        self.size
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// A terminal's input queue (typing and resizes), as the registry keeps it: it counts the bytes
/// typed that its PTY was not given yet, and refuses what would take them past [`INPUT_CAP`].
pub struct Typing {
    data: mpsc::UnboundedSender<Bytes>,
    shared: Arc<Shared>,
}

/// The other end of a [`Typing`], read by the task that writes to the PTY: each input it takes
/// counts as queued until it asks for the next, once the PTY has it.
pub struct Typed {
    data: mpsc::UnboundedReceiver<Bytes>,
    shared: Arc<Shared>,
    /// What the input taken last cost, written by the time the next is asked for.
    writing: usize,
}

/// A terminal's input queue: its sending and its receiving end. It ends once the [`Typing`] is
/// dropped.
pub fn typing() -> (Typing, Typed) {
    let (data, received) = mpsc::unbounded_channel();
    let shared = Arc::<Shared>::default();
    let typing = Typing {
        data,
        shared: shared.clone(),
    };
    let typed = Typed {
        data: received,
        shared,
        writing: 0,
    };
    (typing, typed)
}

impl Typing {
    /// Queues `input` for the PTY: refused ([`INPUT_REFUSED`]) when its cost would take what is
    /// queued past [`INPUT_CAP`] (and one input's cost). Nothing typed is no input; a resize
    /// always goes, in place of one not applied yet. A terminal that is gone takes it and does
    /// nothing with it, as before.
    pub fn send(&self, input: Input) -> Result<(), &'static str> {
        let bytes = match input {
            Input::Data(bytes) => bytes,
            Input::Resize { cols, rows } => {
                *self.shared.size() = Some((cols, rows));
                self.shared.resized.notify_one();
                return Ok(());
            }
        };
        if bytes.is_empty() {
            return Ok(());
        }
        let cost = bytes.len() + INPUT_ENTRY;
        let room = |queued: usize| queued.checked_add(cost).filter(|&n| n <= INPUT_BUDGET);
        (self.shared.queued)
            .try_update(Ordering::Relaxed, Ordering::Relaxed, room)
            .map_err(|_| INPUT_REFUSED)?;
        // Its own copy: a slice of the connection's read buffer would keep all of that buffer.
        if self.data.send(Bytes::copy_from_slice(&bytes)).is_err() {
            self.shared.queued.fetch_sub(cost, Ordering::Relaxed);
        }
        Ok(())
    }

    /// What is queued and not yet written to the PTY: each input's bytes and [`INPUT_ENTRY`].
    pub fn queued(&self) -> usize {
        self.shared.queued.load(Ordering::Relaxed)
    }
}

/// What a terminal's input queue holds at most.
const INPUT_BUDGET: usize = INPUT_CAP + INPUT_ENTRY;

impl Typed {
    /// The next input, once there is one: the size asked last first; `None` once the [`Typing`]
    /// is dropped. What was taken before no longer counts: the PTY has it by now.
    pub async fn recv(&mut self) -> Option<Input> {
        let written = std::mem::take(&mut self.writing);
        self.shared.queued.fetch_sub(written, Ordering::Relaxed);
        loop {
            if let Some((cols, rows)) = self.shared.size().take() {
                return Some(Input::Resize { cols, rows });
            }
            tokio::select! {
                biased;
                bytes = self.data.recv() => {
                    let bytes = bytes?;
                    self.writing = bytes.len() + INPUT_ENTRY;
                    return Some(Input::Data(bytes));
                }
                () = self.shared.resized.notified() => {}
            }
        }
    }

    /// What is queued now, as a test reads it (typing, then the size asked last): still counted
    /// as queued, as nothing wrote it.
    #[cfg(test)]
    pub fn try_recv(&mut self) -> Result<Input, mpsc::error::TryRecvError> {
        let data = self.data.try_recv().map(Input::Data);
        data.or_else(|empty| {
            let size = self.shared.size().take();
            size.map(|(cols, rows)| Input::Resize { cols, rows })
                .ok_or(empty)
        })
    }
}

/// When a terminal last printed something, shared by its output pump and the registry
/// without a lock, so output never waits for one (9.13).
#[derive(Clone)]
pub struct LastOutput {
    start: Instant,
    /// Nanoseconds after `start`.
    since: Arc<AtomicU64>,
}

impl LastOutput {
    pub(crate) fn new() -> Self {
        Self {
            start: Instant::now(),
            since: Arc::default(),
        }
    }

    /// Records output now.
    pub fn touch(&self) {
        let since = u64::try_from(self.start.elapsed().as_nanos()).unwrap_or(u64::MAX);
        self.since.store(since, Ordering::Relaxed);
    }

    pub fn get(&self) -> Instant {
        self.start + Duration::from_nanos(self.since.load(Ordering::Relaxed))
    }
}

/// Output the app has not acknowledged above which a terminal's PTY is no longer read (9.19).
pub const HIGH_WATER: usize = 512 * 1024;
/// Output the app has not acknowledged under which a paused terminal's PTY is read again.
pub const LOW_WATER: usize = 128 * 1024;
/// The largest terminal frame of a replay (26.16): a PTY read's size, so the app's batches stay
/// as they are.
const REPLAY_CHUNK: usize = 64 * 1024;

/// A terminal's output on its way to the app (9.19): its queue holds at most what the app
/// has not acknowledged as written to its screen, or has not been written to its connection yet
/// ([`Pace`]), [`HIGH_WATER`] plus one read, so a flooding terminal slows its own program down,
/// never another terminal nor the service's memory. Clones share the count: the pump sends, the
/// app's `ack` and its writer ([`Queue::written`]) lower it, without a lock.
///
/// A remote service's terminal (26.15) also keeps its last [`RING`] bytes, attached or not, and
/// can be detached from a dropped app: its output then only goes into the ring, and its PTY is
/// never paused, until an app attaches it again ([`Output::reattach`], 26.16).
#[derive(Clone)]
pub struct Output {
    sink: Arc<std::sync::Mutex<Sink>>,
    pace: watch::Sender<Pace>,
}

/// What paces a terminal's PTY (9.19): what its driving app was sent and has not acknowledged,
/// and what of it that app's queue still holds unwritten, as its connection's writer counts it
/// down ([`Queue::written`]). The larger of the two counts, as for a watcher
/// ([`Fanout::pump`]), so an app that acknowledges what it never read is paced all the same
/// (32.8p). Each app the output goes to gets a count of its own.
#[derive(Default)]
struct Pace {
    unacked: usize,
    queued: Arc<AtomicUsize>,
}

impl Pace {
    /// `bytes` sent to an app that has acknowledged none of them, all still in its queue.
    fn sent(bytes: usize) -> Self {
        Self {
            unacked: bytes,
            queued: Arc::new(AtomicUsize::new(bytes)),
        }
    }

    /// What counts against the window.
    fn held(&self) -> usize {
        self.unacked.max(self.queued.load(Ordering::Relaxed))
    }
}

/// What the queue of the app a terminal's output goes to holds of it, unwritten (32.8p): that
/// connection's writer counts it down as it writes, and the PTY is paced by it ([`Pace`]).
#[derive(Clone)]
pub struct Queue {
    queued: Arc<AtomicUsize>,
    pace: watch::Sender<Pace>,
}

impl Queue {
    /// The app's writer wrote `bytes` of this terminal's output to its connection.
    pub fn written(&self, bytes: usize) {
        let less = |n: usize| Some(n.saturating_sub(bytes));
        let _ = (self.queued).try_update(Ordering::Relaxed, Ordering::Relaxed, less);
        // A pump waiting for room looks again.
        self.pace.send_modify(|_| ());
    }

    /// The bytes it holds.
    pub fn queued(&self) -> usize {
        self.queued.load(Ordering::Relaxed)
    }
}

/// `bytes` as terminal frames on `channel`, each at most [`REPLAY_CHUNK`]: slices of one buffer,
/// none copied again (R32.1.8).
fn frames(channel: u32, bytes: Vec<u8>) -> impl Iterator<Item = Frame> {
    let bytes = Bytes::from(bytes);
    let starts = (0..bytes.len()).step_by(REPLAY_CHUNK);
    starts.map(move |at| {
        let end = bytes.len().min(at + REPLAY_CHUNK);
        Frame::terminal(channel, bytes.slice(at..end))
    })
}

/// Where a terminal's output goes: the queue of the app connection attached, on the channel that
/// connection knows it by (29.13: each has its own), the ring of a kept or shared terminal, and
/// the apps watching it (29.14a). Its std lock is never held across an await (9.13).
struct Sink {
    app: Option<(mpsc::UnboundedSender<Frame>, u32)>,
    ring: Option<Ring>,
    /// Where each watcher is in the ring, by its session's id.
    fanout: Fanout<u64>,
    watchers: Vec<Watcher>,
}

/// An app watching a terminal without driving it (29.14a, [`Output::watch`]): its session's id,
/// its queue, the channel it knows the terminal by, and how many bytes of this terminal that
/// queue holds unwritten, as its writer counts them down ([`crate::fanout::Fanout::pump`]
/// counts them as not acknowledged). That count is fed only from here.
pub struct Watcher {
    pub key: u64,
    pub frames: mpsc::UnboundedSender<Frame>,
    pub channel: u32,
    pub queued: Arc<AtomicUsize>,
}

/// The app that drives a terminal (29.14b, [`Output::drive`]): its session's id, its queue and
/// the channel it knows the terminal by.
pub struct Driver {
    pub key: u64,
    pub frames: mpsc::UnboundedSender<Frame>,
    pub channel: u32,
}

impl Watcher {
    /// Queues what a pump gives it: a reset first, then the bytes, in frames of a PTY read.
    fn send(&self, out: Out) {
        let bytes = match out {
            Out::Bytes(bytes) => bytes,
            Out::Reset { offset, bytes } => {
                let reset = hive_protocol::Control::TerminalReset { offset };
                let _ = self.frames.send(Frame::control(self.channel, &reset));
                bytes
            }
        };
        for frame in frames(self.channel, bytes) {
            self.queued
                .fetch_add(frame.payload.len(), Ordering::Relaxed);
            let _ = self.frames.send(frame);
        }
    }
}

impl Sink {
    /// Sends each watcher what it has room for of the ring ([`Fanout::pump`]).
    fn pump(&mut self) {
        let Self {
            ring: Some(ring),
            fanout,
            watchers,
            ..
        } = self
        else {
            return;
        };
        let queued = |key: u64| {
            let watcher = watchers.iter().find(|w| w.key == key);
            watcher.map_or(0, |w| w.queued.load(Ordering::Relaxed))
        };
        // One watcher per key (watching again replaces it), sent `out` itself, not a copy.
        for (key, out) in fanout.pump(ring, queued) {
            let watcher = watchers.iter().filter(|w| w.key == key);
            for (watcher, out) in watcher.zip([out]) {
                watcher.send(out);
            }
        }
    }
}

impl Output {
    /// The output of a terminal to the app's `frames`, on its `channel` there; with a ring when
    /// `kept` (a remote service's terminal, 26.15).
    pub fn new(channel: u32, frames: mpsc::UnboundedSender<Frame>, kept: bool) -> Self {
        let sink = Sink {
            app: Some((frames, channel)),
            ring: kept.then(|| Ring::new(RING)),
            fanout: Fanout::new(WINDOW),
            watchers: Vec::new(),
        };
        Self {
            sink: Arc::new(std::sync::Mutex::new(sink)),
            pace: watch::Sender::new(Pace::default()),
        }
    }

    /// What the queue of the app it goes to holds of it now, for that app's writer to count
    /// down ([`Queue::written`]).
    pub fn queue(&self) -> Queue {
        Queue {
            queued: self.pace.borrow().queued.clone(),
            pace: self.pace.clone(),
        }
    }

    fn sink(&self) -> std::sync::MutexGuard<'_, Sink> {
        self.sink
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Queues `bytes` for the app; above [`HIGH_WATER`] unacknowledged or unwritten ([`Pace`]),
    /// returns only once under [`LOW_WATER`]. False when the app is gone and the terminal is not kept; a kept
    /// one's output goes on into its ring.
    pub async fn send(&self, bytes: &[u8]) -> bool {
        {
            let mut sink = self.sink();
            if let Some(ring) = &mut sink.ring {
                ring.push(bytes);
            }
            // Its watchers never slow it: each gets what its window has room for.
            sink.pump();
            let Some((app, channel)) = &sink.app else {
                return sink.ring.is_some();
            };
            // Counted first: the app may acknowledge it as soon as it is queued.
            self.pace.send_modify(|pace| {
                pace.unacked += bytes.len();
                pace.queued.fetch_add(bytes.len(), Ordering::Relaxed);
            });
            let frame = Frame::terminal(*channel, Bytes::copy_from_slice(bytes));
            if app.send(frame).is_err() {
                return sink.ring.is_some();
            }
        }
        if self.pace.borrow().held() > HIGH_WATER {
            // Never fails: `self` is a sender.
            let room = |pace: &Pace| pace.held() < LOW_WATER;
            let _ = self.pace.subscribe().wait_for(room).await;
        }
        true
    }

    /// Queues a control message for the app on this terminal's channel, in order with its
    /// output and without a lock (17.25: its progress); dropped while detached.
    pub fn control(&self, message: &hive_protocol::Control) {
        if let Some((app, channel)) = &self.sink().app {
            let _ = app.send(Frame::control(*channel, message));
        }
    }

    /// The app wrote `bytes` of this terminal's output to its screen.
    pub fn ack(&self, bytes: u32) {
        let bytes = bytes as usize;
        self.pace
            .send_modify(|pace| pace.unacked = pace.unacked.saturating_sub(bytes));
    }

    /// Stops sending to `frames`, the queue of an app connection that ended (26.15), unless the
    /// output already goes to another one: from now on it only fills the ring, and a pump
    /// waiting for that app's acknowledgements goes on.
    pub fn detach(&self, frames: &mpsc::UnboundedSender<Frame>) {
        let mut sink = self.sink();
        if sink
            .app
            .as_ref()
            .is_some_and(|(app, _)| app.same_channel(frames))
        {
            sink.app = None;
            self.pace.send_replace(Pace::default());
        }
    }

    /// Sends to `frames` from now on, on `channel`, the queue of an app that attached this kept
    /// terminal (26.16), starting with the output it wrote from offset `from` on: what the ring holds
    /// of it, or, once the ring no longer holds `from`, `TerminalReset` and the whole ring. The
    /// replay is the first output of 9.19's window afresh, and nothing the program writes
    /// meanwhile is lost or sent twice (one lock). False, and nothing sent, for a terminal that
    /// is not kept. What the app's queue holds of it ([`Output::queue`]) is given to `register`
    /// before any of the replay is queued, so its writer counts every byte of it down (32.8p).
    /// One already going to `to` does nothing (its count is registered already), so a flood of
    /// `attach_terminal` never replays the ring into a queue again; another connection's (a
    /// takeover's, before the replaced one detached) is taken over, and that one's
    /// [`Output::detach`] then leaves it alone.
    pub fn reattach(
        &self,
        to: mpsc::UnboundedSender<Frame>,
        (channel, from): (u32, u64),
        register: &dyn Fn(Queue),
    ) -> bool {
        let mut sink = self.sink();
        let Some(ring) = &sink.ring else {
            return false;
        };
        if (sink.app.as_ref()).is_some_and(|(app, _)| app.same_channel(&to)) {
            return true;
        }
        let replay = ring.since(from).unwrap_or_else(|| {
            let offset = ring.start();
            let reset = hive_protocol::Control::TerminalReset { offset };
            let _ = to.send(Frame::control(channel, &reset));
            ring.since(offset).unwrap_or_default()
        });
        self.pace.send_replace(Pace::sent(replay.len()));
        register(self.queue());
        for frame in frames(channel, replay) {
            let _ = to.send(frame);
        }
        sink.app = Some((to, channel));
        true
    }

    /// `to` drives this terminal from now on (29.14b): it is sent what its watch was not, from
    /// its offset there (from the ring's end when it did not watch it; a reset first, then the
    /// whole ring, when the ring no longer holds it), and only its acknowledgements pace the PTY;
    /// the app that drove, `was`, watches it from the ring's end, having been sent all of it.
    /// False, and nothing changed, for a terminal with no ring. What `to`'s queue holds of it
    /// ([`Output::queue`]) is given to `register` before any of the replay is queued (32.8p).
    pub fn drive(&self, to: Driver, was: Option<Watcher>, register: &dyn Fn(Queue)) -> bool {
        let mut sink = self.sink();
        let Some(ring) = &sink.ring else {
            return false;
        };
        let (start, end) = (ring.start(), ring.end());
        let from = sink.fanout.offset(to.key).unwrap_or(end);
        let replay = match ring.since(from) {
            Some(replay) => replay,
            None => {
                let reset = hive_protocol::Control::TerminalReset { offset: start };
                let _ = to.frames.send(Frame::control(to.channel, &reset));
                ring.since(start).unwrap_or_default()
            }
        };
        sink.fanout.unwatch(to.key);
        sink.watchers.retain(|w| w.key != to.key);
        self.pace.send_replace(Pace::sent(replay.len()));
        register(self.queue());
        for frame in frames(to.channel, replay) {
            let _ = to.frames.send(frame);
        }
        sink.app = Some((to.frames, to.channel));
        if let Some(was) = was {
            sink.fanout.watch(was.key, end);
            sink.watchers.retain(|w| w.key != was.key);
            sink.watchers.push(was);
        }
        true
    }

    /// Gives the terminal a ring from now on, when it has none: a shared service's (29.14a), so
    /// it can be watched.
    pub fn ring(&self) {
        self.ring_if(true);
    }

    /// [`Output::ring`], when `wanted`.
    pub fn ring_if(&self, wanted: bool) {
        let mut sink = self.sink();
        if wanted && sink.ring.is_none() {
            sink.ring = Some(Ring::new(RING));
        }
    }

    /// Whether it has a ring, so it can be watched (29.14a).
    pub fn has_ring(&self) -> bool {
        self.sink().ring.is_some()
    }

    /// No watcher reads what this terminal wrote until now (29.14a): its space is shared from
    /// now on.
    pub fn floor(&self) {
        let mut sink = self.sink();
        let end = sink.ring.as_ref().map_or(0, Ring::end);
        sink.fanout.floor(end);
    }

    /// `watcher` watches this terminal from offset `from` (past the ring's end: from its end),
    /// sent what its window has room for at once; a session watching already is moved there.
    /// False, and nothing sent, for a terminal with no ring.
    pub fn watch(&self, watcher: Watcher, from: u64) -> bool {
        let mut sink = self.sink();
        let Some(ring) = &sink.ring else {
            return false;
        };
        let from = from.min(ring.end());
        let key = watcher.key;
        sink.watchers.retain(|w| w.key != key);
        sink.watchers.push(watcher);
        sink.fanout.watch(key, from);
        sink.pump();
        true
    }

    /// The session `key` no longer watches this terminal.
    pub fn unwatch(&self, key: u64) {
        let mut sink = self.sink();
        sink.fanout.unwatch(key);
        sink.watchers.retain(|w| w.key != key);
    }

    /// A watcher's queue was all written: what was held back while it held some goes out now
    /// (29.14a).
    pub fn drained(&self) {
        self.sink().pump();
    }

    /// The watcher `key`'s app wrote `bytes` of this terminal's output: it is sent more if it
    /// has room now. Never the PTY's pace: only the driver's acknowledgements are ([`Output::ack`]).
    pub fn watched(&self, key: u64, bytes: u32) {
        let mut sink = self.sink();
        sink.fanout.ack(key, bytes);
        sink.pump();
    }

    /// What `read` makes of the ring of a kept terminal (its offsets and the bytes still held,
    /// for a replay, 26.16); `None` for a terminal that is not kept.
    pub fn kept<R>(&self, read: impl FnOnce(&Ring) -> R) -> Option<R> {
        self.sink().ring.as_ref().map(read)
    }
}

/// Starts the shell (see [`shell`]) on a new PTY in `cwd`, with `bin_dir` first on `PATH`
/// and `HIVE_TERMINAL_ID` set, plus `env` (its space's, 6.14, and its worktree's `HIVE_*`,
/// 6.8). Returns the registry entry, its input queue (typing and resizes; it ends once
/// every sender is dropped), the output side and the child. `shell` is the native Windows
/// setting (12.5.3): Unix terminals always run the shell above.
#[cfg(unix)]
pub fn spawn(
    id: u32,
    cwd: &str,
    size: (u16, u16),
    bin_dir: &Path,
    env: &[(&'static str, String)],
    shell: hive_protocol::TerminalShell,
) -> Result<(Terminal, Typing, Pty, Child), String> {
    spawn_on(open_pty, id, cwd, size, bin_dir, env, shell)
}

/// A new PTY, both its ends close-on-exec from the moment they are opened (R32.5.9): a process
/// another thread spawns meanwhile (a language server, git) never inherits either.
/// `pty_process::open` opens the master without it (`posix_openpt` cannot ask for it on macOS)
/// and sets it only after `grantpt` and `unlockpt`: a spawn in between inherited the master. Its
/// terminal end was already opened close-on-exec (std's `OpenOptions`), as here. The shell
/// still gets the terminal end: spawning makes it its 0, 1 and 2.
#[cfg(unix)]
pub(crate) fn open_pty() -> pty_process::Result<(pty_process::Pty, pty_process::Pts)> {
    use nix::fcntl::{FcntlArg, OFlag, fcntl, open};
    use nix::sys::stat::Mode;
    let io = std::io::Error::from;
    let flags = (OFlag::O_RDWR.union(OFlag::O_NOCTTY)).union(OFlag::O_CLOEXEC);
    let master = open("/dev/ptmx", flags, Mode::empty()).map_err(io)?;
    // SAFETY: what `/dev/ptmx` opens is a new PTY master, owned by nothing else.
    let master = unsafe { nix::pty::PtyMaster::from_owned_fd(master) };
    nix::pty::grantpt(&master).map_err(io)?;
    nix::pty::unlockpt(&master).map_err(io)?;
    let name = pts_name(&master).map_err(io)?;
    let pts = open(name.as_str(), flags, Mode::empty()).map_err(io)?;
    let master = std::os::fd::OwnedFd::from(master);
    let status = OFlag::from_bits_retain(fcntl(&master, FcntlArg::F_GETFL).map_err(io)?);
    fcntl(&master, FcntlArg::F_SETFL(status.union(OFlag::O_NONBLOCK))).map_err(io)?;
    // SAFETY: an open PTY master in nonblocking mode, as `from_fd` asks, owned by nothing else.
    let pty = unsafe { pty_process::Pty::from_fd(master) }?;
    // SAFETY: the open terminal end of that PTY.
    let pts = unsafe { pty_process::Pts::from_fd(pts) };
    Ok((pty, pts))
}

/// The path of `master`'s terminal end.
#[cfg(target_os = "linux")]
fn pts_name(master: &nix::pty::PtyMaster) -> nix::Result<String> {
    nix::pty::ptsname_r(master)
}

/// What runs out when opening a PTY fails with `ENXIO`.
#[cfg(target_os = "macos")]
const NO_PTY: &str = "no pseudo-terminal is left: macOS has kern.tty.ptmx_max of them \
    (511 by default) for every app together; close terminals in Hive or in other apps, or \
    raise it with `sudo sysctl -w kern.tty.ptmx_max=<n>`";
#[cfg(all(unix, not(target_os = "macos")))]
const NO_PTY: &str = "no pseudo-terminal is left: the system's limit is reached; close \
    terminals in Hive or in other apps";

/// Why opening a PTY failed: `ENXIO` means none is left (17.6).
#[cfg(unix)]
fn open_failed(err: &pty_process::Error) -> String {
    // An OS error reads the same whichever layer reported it (std, or rustix's `Errno`, which
    // is displayed as the `io::Error` it converts to).
    let enxio = std::io::Error::from_raw_os_error(nix::libc::ENXIO);
    let err = err.to_string();
    if err == enxio.to_string() {
        return NO_PTY.to_owned();
    }
    err
}

/// [`spawn`] on the PTY that `open` gives.
#[cfg(unix)]
fn spawn_on(
    open: impl FnOnce() -> pty_process::Result<(pty_process::Pty, pty_process::Pts)>,
    id: u32,
    cwd: &str,
    (cols, rows): (u16, u16),
    bin_dir: &Path,
    env: &[(&'static str, String)],
    _shell: hive_protocol::TerminalShell,
) -> Result<(Terminal, Typing, Pty, Child), String> {
    let failed = |why: String| format!("cannot start a terminal in {cwd}: {why}");
    let (pty, pts) = open().map_err(|err| failed(open_failed(&err)))?;
    let start = || -> pty_process::Result<_> {
        pty.resize(Size::new(rows, cols))?;
        let mut command = shell(bin_dir);
        // Never the service's own guards (28.1).
        for guard in crate::wrapper::GUARDS {
            command = command.env_remove(guard);
        }
        let child = command
            .env("HIVE_TERMINAL_ID", id.to_string())
            .env("TERM", "xterm-256color")
            .envs(locale_env().iter().cloned())
            .envs(env.iter().cloned())
            .current_dir(cwd)
            .spawn(pts)?;
        // The shell leads its own session, so its pid is the session id. A child always has
        // one right after spawning; without it there is no session to end, so no terminal.
        let pid = child
            .id()
            .ok_or(std::io::Error::other("the shell has no pid"))?;
        Ok((child, pid))
    };
    let (child, pid) = start().map_err(|err| failed(err.to_string()))?;
    let (output, writer) = pty.into_split();
    let (input, typed) = typing();
    tokio::spawn(feed(writer, typed));
    Ok((
        Terminal {
            session: pid as i32,
            watch: Watch::default(),
            last_output: LastOutput::new(),
            claude_dir: None,
        },
        input,
        output,
        child,
    ))
}

/// The locale and name variables every terminal gets (D18.2), worked out once: neither the
/// service's environment nor the system locale changes while it runs. The daemon asks for it
/// at start, off any lock, and again before it locks the terminals to open one, so a slow
/// `defaults` (at most [`crate::macos::LOCALE_TIMEOUT`]) never holds the other terminals.
#[cfg(unix)]
pub fn locale_env() -> &'static [(&'static str, String)] {
    static ENV: std::sync::OnceLock<Vec<(&'static str, String)>> = std::sync::OnceLock::new();
    ENV.get_or_init(|| {
        let set = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
        let exists = locale::listed(Path::new(locale::LOCALE_DIR));
        #[cfg(target_os = "macos")]
        let (system, fallback) = (
            crate::macos::system_locale(crate::macos::apple_locale(), crate::macos::LOCALE_TIMEOUT),
            locale::MAC_FALLBACK,
        );
        // Linux has no system locale besides the environment's.
        #[cfg(target_os = "linux")]
        let (system, fallback) = (None::<String>, locale::LINUX_FALLBACK);
        locale::terminal_env(system.as_deref(), exists, set, fallback)
    })
}

/// Whether this Linux service is a remote one (26.14, `hive daemon --remote`): its terminals and
/// its own `PATH` then come from the user's login shell, as on macOS, not from WSL's fish.
#[cfg(target_os = "linux")]
static REMOTE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Records whether this service is a remote one, once, before anything starts a shell.
#[cfg(target_os = "linux")]
pub fn set_remote(remote: bool) {
    REMOTE.store(remote, Ordering::SeqCst);
}

/// Whether this service is a remote one (see [`set_remote`]).
#[cfg(target_os = "linux")]
pub fn remote() -> bool {
    REMOTE.load(Ordering::SeqCst)
}

/// fish, with `bin_dir` put first on `PATH` after the user's config (WSL); on a remote service
/// the user's login shell.
#[cfg(target_os = "linux")]
fn shell(bin_dir: &Path) -> pty_process::Command {
    if remote() {
        return login_shell(bin_dir);
    }
    pty_process::Command::new("fish")
        .arg("-C")
        .arg(path_command(bin_dir))
}

#[cfg(target_os = "macos")]
use login_shell as shell;

/// The user's login shell (`$SHELL`, else [`login::DEFAULT_SHELL`] when it cannot run),
/// started as [`login::launch`] says: macOS, and a remote Linux service.
#[cfg(unix)]
fn login_shell(bin_dir: &Path) -> pty_process::Command {
    let var = std::env::var_os;
    let path = var("PATH");
    let shell = login::user_shell(var("SHELL"), path.as_deref());
    let launch = login::launch(shell, var("ZDOTDIR"), path, bin_dir);
    pty_process::Command::new(launch.program)
        .args(launch.args)
        .envs(launch.env)
}

/// fish command run after the user's config: puts `bin_dir` first on `PATH` for this shell only.
/// Never `fish_add_path` without flags: it would persist through a universal variable.
fn path_command(bin_dir: &Path) -> String {
    let dir = bin_dir
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('\'', "\\'");
    format!("set -gx PATH '{dir}' $PATH")
}

/// How a login shell starts on macOS and on a remote Linux service (26.14) so that Hive's bin
/// dir stays first on `PATH`: a GUI app gets only `/usr/bin:/bin`, sshd's minimal one, and the
/// login files (`path_helper` among them) reorder `PATH`, so the bin dir goes first only after
/// they ran. Portable, so tested everywhere.
pub mod login {
    #[cfg(unix)]
    use std::ffi::OsStr;
    use std::ffi::OsString;
    use std::io;
    use std::path::{Path, PathBuf};

    /// Used when `$SHELL` is unset or cannot run: macOS's default shell; elsewhere `sh`.
    #[cfg(target_os = "macos")]
    pub const DEFAULT_SHELL: &str = "/bin/zsh";
    #[cfg(not(target_os = "macos"))]
    pub const DEFAULT_SHELL: &str = "/bin/sh";

    /// The shell to start for `shell` (`$SHELL`) with the service's `path`: on Linux only one
    /// that can run ([`usable`]); on macOS `shell` as it is, as before 26.14.
    #[cfg(unix)]
    pub fn user_shell(shell: Option<OsString>, path: Option<&OsStr>) -> Option<OsString> {
        #[cfg(target_os = "linux")]
        let shell = usable(shell, path);
        #[cfg(target_os = "macos")]
        let _ = path;
        shell
    }

    /// The absolute path of `shell` (`$SHELL`) when it can run: an absolute path to an
    /// executable file, or a name found as one in the absolute folders of `path` (the
    /// service's `PATH`). None otherwise (a relative path too: the terminal starts in a
    /// worktree, whose files must never run), so that [`launch`] starts [`DEFAULT_SHELL`]
    /// instead of a terminal that fails to open.
    #[cfg(unix)]
    pub fn usable(shell: Option<OsString>, path: Option<&OsStr>) -> Option<OsString> {
        let shell = PathBuf::from(shell?);
        let runs = |file: &Path| {
            let meta = file.metadata();
            meta.is_ok_and(|meta| meta.is_file() && crate::mode::executable(&meta))
        };
        let found = if shell.as_os_str().as_encoded_bytes().contains(&b'/') {
            Some(shell).filter(|shell| shell.is_absolute() && runs(shell))
        } else if shell.as_os_str().is_empty() {
            None
        } else {
            let dirs = path.into_iter().flat_map(std::env::split_paths);
            let absolute = dirs.filter(|dir| dir.is_absolute());
            absolute.map(|dir| dir.join(&shell)).find(|file| runs(file))
        };
        found.map(PathBuf::into_os_string)
    }

    /// Whether `file`, as the value of `ENV`, would be read as it is: a POSIX shell expands
    /// `ENV`, so a `$`, a backtick or a backslash in it would change it, or run something.
    fn plain(file: &Path) -> bool {
        let bytes = file.as_os_str().as_encoded_bytes();
        !bytes.iter().any(|b| matches!(b, b'$' | b'`' | b'\\'))
    }

    /// A shell's program, arguments and extra environment.
    #[derive(Debug, PartialEq, Eq)]
    pub struct Launch {
        pub program: OsString,
        pub args: Vec<OsString>,
        pub env: Vec<(&'static str, OsString)>,
    }

    /// Hive's shell startup files, beside the bin dir: `<data>/hive/shell`.
    pub fn startup_dir(bin_dir: &Path) -> PathBuf {
        bin_dir.with_file_name("shell")
    }

    /// How to start `shell` (`$SHELL`) as a login shell. zsh reads Hive's `ZDOTDIR`, whose
    /// files run the user's (from `zdotdir`, else `HOME`) and then put the bin dir first;
    /// bash reads Hive's rc file, which does the same with the login profile; fish runs a
    /// command after its config. Any other shell gets the bin dir first on `path`; `sh` and
    /// `dash` also get it again, if their login profile moved it, from Hive's `ENV` file, which
    /// an interactive one reads after the profile (unless that path holds a `$`, a backtick or
    /// a backslash, which `ENV`'s expansion would change).
    pub fn launch(
        shell: Option<OsString>,
        zdotdir: Option<OsString>,
        path: Option<OsString>,
        bin_dir: &Path,
    ) -> Launch {
        // The service's environment: empty counts as unset.
        let set = |value: Option<OsString>| value.filter(|value| !value.is_empty());
        let (shell, zdotdir, path) = (set(shell), set(zdotdir), set(path));
        let program = shell.unwrap_or_else(|| DEFAULT_SHELL.into());
        let name = Path::new(&program).file_name().unwrap_or_default();
        let startup = startup_dir(bin_dir);
        let bin = OsString::from(bin_dir);
        let (args, env): (Vec<OsString>, _) = match name.to_str() {
            Some("fish") => {
                let command = super::path_command(bin_dir);
                (vec!["-l".into(), "-C".into(), command.into()], vec![])
            }
            Some("zsh") => {
                let mut env = vec![("HIVE_BIN_DIR", bin), ("ZDOTDIR", startup.into())];
                env.extend(zdotdir.map(|dir| ("HIVE_USER_ZDOTDIR", dir)));
                (vec!["-l".into()], env)
            }
            Some("bash") => {
                let rc = startup.join("bashrc").into();
                (vec!["--rcfile".into(), rc], vec![("HIVE_BIN_DIR", bin)])
            }
            other => {
                let mut first = bin.clone();
                if let Some(path) = path {
                    first.push(":");
                    first.push(path);
                }
                let mut env = vec![("PATH", first)];
                // Only `sh` and `dash` read Hive's `ENV` file: ksh and mksh read the user's rc
                // file only while `ENV` is unset.
                let shrc = startup.join("shrc");
                if matches!(other, Some("sh" | "dash")) && plain(&shrc) {
                    env.extend([("HIVE_BIN_DIR", bin), ("ENV", shrc.into())]);
                }
                (vec!["-l".into()], env)
            }
        };
        Launch { program, args, env }
    }

    /// Runs one of the user's zsh startup files from their `ZDOTDIR`, keeping Hive's in
    /// between (the user's `.zshenv` may move their `ZDOTDIR`).
    fn zsh_file(name: &str) -> String {
        format!(
            "ZDOTDIR=$HIVE_USER_ZDOTDIR\n\
             [[ -f $ZDOTDIR/{name} ]] && builtin source $ZDOTDIR/{name}\n\
             HIVE_USER_ZDOTDIR=$ZDOTDIR\n\
             ZDOTDIR=$HIVE_ZDOTDIR\n"
        )
    }

    /// The startup files, by name: zsh's four (`.zlogin` runs last in a login shell), bash's
    /// rc file, which reads what a login bash reads, and the `ENV` file of any other shell.
    pub fn startup_files() -> Vec<(&'static str, String)> {
        let header =
            "# Written by Hive: runs your startup files, then puts Hive's bin dir first on PATH.\n";
        let zshenv = "HIVE_ZDOTDIR=$ZDOTDIR\nHIVE_USER_ZDOTDIR=${HIVE_USER_ZDOTDIR:-$HOME}\n";
        // `/etc/zshrc` (macOS) put the history in Hive's folder: move it to the user's.
        let zshrc_history = "[[ $HISTFILE == \"$HIVE_ZDOTDIR\"/* ]] && \
                             HISTFILE=${HIVE_USER_ZDOTDIR:-$HOME}/.zsh_history\n";
        // Long-command alerts (18.40): mark each command with OSC 133 `C` / `D;<exit>`, as
        // fish 4 does, unless a hook of the user's config already emits OSC 133. `emulate -L
        // zsh` keeps the user's options (e.g. `nounset`) out; `$?` is read before it.
        let zshrc_marks = r#"() {
  emulate -L zsh
  local f
  for f in precmd preexec $precmd_functions $preexec_functions; do
    [[ ${functions[$f]} == *'133;'* ]] && return
  done
  autoload -Uz add-zsh-hook
  _hive_preexec() { emulate -L zsh; _hive_ran=1; print -n '\e]133;C\a' }
  _hive_precmd() {
    local s=$?
    emulate -L zsh
    (( ${_hive_ran:-0} )) && print -n "\e]133;D;$s\a"
    _hive_ran=0
  }
  add-zsh-hook preexec _hive_preexec
  add-zsh-hook precmd _hive_precmd
}
"#;
        let zlogin = "ZDOTDIR=$HIVE_USER_ZDOTDIR\n\
                      export PATH=\"$HIVE_BIN_DIR:$PATH\"\n\
                      unset HIVE_BIN_DIR HIVE_ZDOTDIR HIVE_USER_ZDOTDIR\n";
        let bashrc = "[ -f /etc/profile ] && . /etc/profile\n\
                      if [ -f ~/.bash_profile ]; then . ~/.bash_profile\n\
                      elif [ -f ~/.bash_login ]; then . ~/.bash_login\n\
                      elif [ -f ~/.profile ]; then . ~/.profile\n\
                      fi\n\
                      export PATH=\"$HIVE_BIN_DIR:$PATH\"\n\
                      unset HIVE_BIN_DIR\n";
        // Unset once read: a nested interactive `sh` reads no `ENV`, as without Hive.
        let shrc = "if [ -n \"$HIVE_BIN_DIR\" ]; then\n\
                    \x20 case $PATH in\n\
                    \x20   \"$HIVE_BIN_DIR\" | \"$HIVE_BIN_DIR\":*) ;;\n\
                    \x20   *) PATH=\"$HIVE_BIN_DIR:$PATH\" ;;\n\
                    \x20 esac\n\
                    \x20 export PATH\n\
                    fi\n\
                    unset HIVE_BIN_DIR ENV\n";
        vec![
            (
                ".zshenv",
                format!("{header}{zshenv}{}", zsh_file(".zshenv")),
            ),
            (".zprofile", format!("{header}{}", zsh_file(".zprofile"))),
            (
                ".zshrc",
                format!("{header}{zshrc_history}{}{zshrc_marks}", zsh_file(".zshrc")),
            ),
            (
                ".zlogin",
                format!("{header}{}{zlogin}", zsh_file(".zlogin")),
            ),
            ("bashrc", format!("{header}{bashrc}")),
            ("shrc", format!("{header}{shrc}")),
        ]
    }

    /// Writes the startup files next to the bin dir, replacing earlier versions.
    pub fn install(bin_dir: &Path) -> io::Result<()> {
        let dir = startup_dir(bin_dir);
        std::fs::create_dir_all(&dir)?;
        for (name, contents) in startup_files() {
            crate::wrapper::write_atomic(&dir.join(name), contents.as_bytes(), 0o644)?;
        }
        Ok(())
    }

    // Unix shells and paths: macOS's login shells.
    #[cfg(unix)]
    #[cfg(test)]
    mod tests {
        use super::*;

        fn os(values: &[&str]) -> Vec<OsString> {
            values.iter().map(OsString::from).collect()
        }

        #[test]
        fn each_shell_starts_as_a_login_shell_with_the_bin_dir_last_on_top() {
            let bin = Path::new("/d/hive/bin");
            let at = |shell: Option<&str>, zdotdir: Option<&str>| {
                launch(
                    shell.map(OsString::from),
                    zdotdir.map(OsString::from),
                    Some("/usr/bin:/bin".into()),
                    bin,
                )
            };
            let zsh = || Launch {
                program: "/bin/zsh".into(),
                args: os(&["-l"]),
                env: vec![
                    ("HIVE_BIN_DIR", "/d/hive/bin".into()),
                    ("ZDOTDIR", "/d/hive/shell".into()),
                ],
            };
            assert_eq!(at(Some("/bin/zsh"), None), zsh());
            let mut own = at(Some("/opt/zsh"), Some("/u/z"));
            assert_eq!(own.env.pop(), Some(("HIVE_USER_ZDOTDIR", "/u/z".into())));
            assert_eq!(own.env, zsh().env);
            let bash = at(Some("/bin/bash"), None);
            assert_eq!(bash.args, os(&["--rcfile", "/d/hive/shell/bashrc"]));
            assert_eq!(bash.env, vec![("HIVE_BIN_DIR", "/d/hive/bin".into())]);
            let fish = at(Some("/opt/homebrew/bin/fish"), None);
            let set = "set -gx PATH '/d/hive/bin' $PATH";
            assert_eq!(fish.args, os(&["-l", "-C", set]));
            assert!(fish.env.is_empty());
            // ksh and mksh: only `PATH`, so they still read the user's rc file.
            let ksh = at(Some("/bin/ksh"), None);
            assert_eq!(ksh.args, os(&["-l"]));
            assert_eq!(ksh.env, vec![("PATH", "/d/hive/bin:/usr/bin:/bin".into())]);
            let sh_env = |path: &str| {
                vec![
                    ("PATH", path.into()),
                    ("HIVE_BIN_DIR", "/d/hive/bin".into()),
                    ("ENV", "/d/hive/shell/shrc".into()),
                ]
            };
            let sh = |path: &str| Launch {
                program: "/bin/sh".into(),
                args: os(&["-l"]),
                env: sh_env(path),
            };
            assert_eq!(at(Some("/bin/sh"), None), sh("/d/hive/bin:/usr/bin:/bin"));
            let dash = at(Some("/usr/bin/dash"), None);
            assert_eq!(dash.env, sh_env("/d/hive/bin:/usr/bin:/bin"));
            let bare = launch(Some("sh".into()), None, Some("".into()), bin);
            assert_eq!(bare.env, sh_env("/d/hive/bin"));
            // Unset or empty: macOS's zsh, else `sh`.
            #[cfg(target_os = "macos")]
            let (unset, empty) = (zsh(), zsh());
            #[cfg(not(target_os = "macos"))]
            let (unset, empty) = (sh("/d/hive/bin:/usr/bin:/bin"), sh("/d/hive/bin"));
            assert_eq!(at(None, None), unset);
            assert_eq!(launch(Some("".into()), Some("".into()), None, bin), empty);
            // `ENV` is expanded: a data path it would change gets no `ENV` file.
            for odd in ["/d/$x/bin", "/d/`x`/bin", "/d/a\\b/bin"] {
                let odd = launch(Some("/bin/sh".into()), None, None, Path::new(odd));
                assert_eq!(odd.env.len(), 1, "{odd:?}");
                assert_eq!(odd.env[0].0, "PATH");
            }
        }

        #[test]
        fn only_a_shell_that_can_run_is_usable() {
            use std::os::unix::fs::PermissionsExt;
            let dir = tempfile::tempdir().unwrap();
            let file = |name: &str, mode: u32| {
                let path = dir.path().join(name);
                std::fs::write(&path, "").unwrap();
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
                path.into_os_string()
            };
            let (runs, plain) = (file("runs", 0o755), file("plain", 0o644));
            let dirs = std::env::join_paths(["rel".as_ref(), dir.path()]).unwrap();
            let path = Some(dirs.as_os_str());
            let usable = |shell: &OsStr| super::usable(Some(shell.into()), path);
            assert_eq!(usable(&runs), Some(runs.clone()));
            // A name is started by the absolute path it was found at.
            assert_eq!(usable("runs".as_ref()), Some(runs.clone()));
            // A relative path never, though it leads to `runs` from here: a terminal starts
            // it from its worktree.
            let cwd = std::env::current_dir().unwrap();
            let up = "../".repeat(cwd.components().count() - 1);
            let from_root = Path::new(&runs).strip_prefix("/").unwrap();
            let relative = format!("{up}{}", from_root.display());
            assert!(
                Path::new(&relative).is_relative() && Path::new(&relative).is_file(),
                "{relative}"
            );
            for unusable in [
                plain,
                "plain".into(),
                dir.path().into(),
                "".into(),
                relative.into(),
                "bin/runs".into(),
            ] {
                assert_eq!(usable(&unusable), None, "{unusable:?}");
            }
            assert_eq!(usable("missing".as_ref()), None);
            assert_eq!(usable(&dir.path().join("missing").into_os_string()), None);
            assert_eq!(super::usable(None, path), None);
            assert_eq!(super::usable(Some("runs".into()), None), None);
            // Only absolute folders are looked in.
            let here = Some(OsStr::new("."));
            assert!(!cwd.join("runs").exists());
            assert_eq!(super::usable(Some("runs".into()), here), None);
        }

        #[test]
        fn sh_runs_the_login_profile_then_its_env_file_puts_the_bin_dir_first() {
            let dir = tempfile::tempdir().unwrap();
            let bin = dir.path().join("bin");
            install(&bin).unwrap();
            let home = dir.path().join("home");
            std::fs::create_dir(&home).unwrap();
            let profile = "export PATH=/user/first:$PATH\nexport HIVE_TEST_RC=read\n";
            std::fs::write(home.join(".profile"), profile).unwrap();
            let sh = launch(
                Some("/bin/sh".into()),
                None,
                Some("/usr/bin:/bin".into()),
                &bin,
            );
            let echo = "echo \"rc=$HIVE_TEST_RC first=${PATH%%:*} left=$HIVE_BIN_DIR$ENV.\"";
            let out = std::process::Command::new(&sh.program)
                .args(&sh.args)
                .args(["-i", "-c", echo])
                .env_clear()
                .env("HOME", &home)
                .envs(sh.env)
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&out.stdout);
            let want = format!("rc=read first={} left=.", bin.display());
            assert!(stdout.contains(&want), "{out:?}");
        }

        #[test]
        fn startup_files_are_written_beside_the_bin_dir() {
            let dir = tempfile::tempdir().unwrap();
            let bin = dir.path().join("bin");
            install(&bin).unwrap();
            for (name, contents) in startup_files() {
                let written = std::fs::read_to_string(dir.path().join("shell").join(name));
                assert_eq!(written.unwrap(), contents, "{name}");
            }
            let zshrc = std::fs::read_to_string(dir.path().join("shell/.zshrc")).unwrap();
            assert!(zshrc.contains("builtin source $ZDOTDIR/.zshrc"), "{zshrc}");
        }

        #[test]
        fn bash_runs_the_login_profile_then_puts_the_bin_dir_first() {
            let dir = tempfile::tempdir().unwrap();
            let bin = dir.path().join("bin");
            install(&bin).unwrap();
            let home = dir.path().join("home");
            std::fs::create_dir(&home).unwrap();
            let profile = "export PATH=/user/first:$PATH\nexport HIVE_TEST_RC=read\n";
            std::fs::write(home.join(".bash_profile"), profile).unwrap();
            let bash = launch(Some("bash".into()), None, None, &bin);
            let echo = "echo \"rc=$HIVE_TEST_RC first=${PATH%%:*} left=$HIVE_BIN_DIR.\"";
            let out = std::process::Command::new(&bash.program)
                .args(&bash.args)
                .args(["-i", "-c", echo])
                .env_clear()
                .env("HOME", &home)
                .env("PATH", "/usr/bin:/bin")
                .envs(bash.env)
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&out.stdout);
            let want = format!("rc=read first={} left=.", bin.display());
            assert!(stdout.contains(&want), "{out:?}");
        }
    }
}

/// How a terminal starts on native Windows (12.5.3): its shell, command line and environment.
/// Portable, so tested everywhere; `crate::windows::terminal` starts it on a ConPTY.
pub mod conpty {
    use std::collections::BTreeMap;
    use std::ffi::{OsStr, OsString};
    use std::path::{Path, PathBuf};

    use hive_protocol::TerminalShell;

    /// What PowerShell runs once its profile ran: its prompt (the user's, wrapped) first moves
    /// the process's working folder to its file-system location. PowerShell's `cd` moves only
    /// its location, and a worktree is refused removal while some process works in it
    /// (`windows::inside`). No `"` and no trailing `\`: [`command_line`] quotes it as it is.
    pub const FOLLOW: &str = "$__hivePrompt = $function:prompt; function global:prompt { try { \
        [Environment]::CurrentDirectory = (Get-Location -PSProvider FileSystem).ProviderPath \
        } catch {}; & $__hivePrompt }";

    /// The program and arguments of `shell`, programs found in the absolute folders of `path`
    /// (the service's `PATH`), else in `System32` of `root` (`%SystemRoot%`, else
    /// `C:\Windows`): PowerShell (see [`powershell`]) running [`FOLLOW`]; `cmd`; Git Bash
    /// (see [`git_bash`]) reading Hive's rc file beside `bin_dir`, which runs what a login
    /// bash runs and then puts `bin_dir` first on `PATH` (a login bash's profile puts Git's
    /// own folders first), as on macOS ([`super::login`]).
    pub fn shell(
        shell: TerminalShell,
        path: &OsStr,
        root: Option<&OsStr>,
        bin_dir: &Path,
    ) -> Result<Vec<OsString>, String> {
        match shell {
            TerminalShell::Default => {
                let program = powershell(path, root);
                let args = [program, "-NoExit".into(), "-Command".into(), FOLLOW.into()];
                Ok(args.to_vec())
            }
            TerminalShell::Cmd => {
                let found = find(path, "cmd.exe");
                Ok(vec![
                    found.unwrap_or_else(|| system(root).join("cmd.exe").into()),
                ])
            }
            TerminalShell::GitBash => {
                let bash = git_bash(path).ok_or("Git Bash was not found: no git.exe on PATH")?;
                let rc = msys_path(&super::login::startup_dir(bin_dir).join("bashrc"));
                let args = [
                    bash.into_os_string(),
                    "--rcfile".into(),
                    rc.into(),
                    "-i".into(),
                ];
                Ok(args.to_vec())
            }
        }
    }

    /// `System32` of `root` (`%SystemRoot%`, else `C:\Windows`).
    fn system(root: Option<&OsStr>) -> PathBuf {
        Path::new(root.unwrap_or(OsStr::new(r"C:\Windows"))).join("System32")
    }

    /// The files `name` in the absolute folders of `path` (a relative folder would find a
    /// program of whatever folder the service is in).
    fn on_path<'a>(path: &'a OsStr, name: &'a str) -> impl Iterator<Item = PathBuf> + 'a {
        let dirs = std::env::split_paths(path).filter(|dir| dir.is_absolute());
        dirs.map(move |dir| dir.join(name))
            .filter(|file| file.is_file())
    }

    /// The first file `name` in the absolute folders of `path`.
    fn find(path: &OsStr, name: &str) -> Option<OsString> {
        on_path(path, name).next().map(PathBuf::into_os_string)
    }

    /// PowerShell: `pwsh` when on `path`, else Windows PowerShell (on `path`, else in
    /// `System32` of `root`).
    pub fn powershell(path: &OsStr, root: Option<&OsStr>) -> OsString {
        let found = find(path, "pwsh.exe").or_else(|| find(path, "powershell.exe"));
        let windows = || {
            system(root)
                .join(r"WindowsPowerShell\v1.0\powershell.exe")
                .into()
        };
        found.unwrap_or_else(windows)
    }

    /// Git Bash: the `bin\bash.exe` two folders above the first `git.exe` on `path` that has
    /// one (`<Git>\cmd\git.exe`).
    pub fn git_bash(path: &OsStr) -> Option<PathBuf> {
        let above = |mut git: PathBuf| {
            git.pop();
            git.pop();
            git.extend(["bin", "bash.exe"]);
            git
        };
        on_path(path, "git.exe")
            .map(above)
            .find(|bash| bash.is_file())
    }

    /// `path` as Git Bash writes it: `/` between names, and a drive `C:` as `/c`.
    pub fn msys_path(path: &Path) -> String {
        let text = path.to_string_lossy().replace('\\', "/");
        match text.as_bytes() {
            [drive, b':', ..] if drive.is_ascii_alphabetic() => {
                format!("/{}{}", char::from(drive.to_ascii_lowercase()), &text[2..])
            }
            _ => text,
        }
    }

    /// The command line of `args` as `CreateProcessW` takes it: an argument holding a space
    /// or a tab is quoted.
    // ponytail: no escaping of `"` or a trailing `\`: the arguments are a program's path (no
    // `"` in a Windows path, and it ends in `.exe`) and fixed words.
    pub fn command_line(args: &[OsString]) -> OsString {
        let mut line = OsString::new();
        for (n, arg) in args.iter().enumerate() {
            let bytes = arg.as_encoded_bytes();
            let quote = if bytes.contains(&b' ') || bytes.contains(&b'\t') {
                "\""
            } else {
                ""
            };
            line.push(if n == 0 { "" } else { " " });
            line.push(quote);
            line.push(arg);
            line.push(quote);
        }
        line
    }

    /// A terminal's environment: `base` (the service's) with `set` over it, names compared
    /// ignoring case as Windows does, then `bin_dir` first on `PATH`, and as `HIVE_BIN_DIR`
    /// in Git Bash's form (for Hive's bash rc file, which unsets it); sorted by name, as
    /// `CreateProcessW` wants it.
    pub fn environment(
        base: impl IntoIterator<Item = (OsString, OsString)>,
        set: impl IntoIterator<Item = (OsString, OsString)>,
        bin_dir: &Path,
    ) -> Vec<(OsString, OsString)> {
        let mut vars = BTreeMap::new();
        let bash_bin = ("HIVE_BIN_DIR".into(), msys_path(bin_dir).into());
        for (name, value) in base.into_iter().chain(set).chain([bash_bin]) {
            vars.insert(name.to_string_lossy().to_uppercase(), (name, value));
        }
        let (name, old) = vars
            .remove("PATH")
            .unwrap_or_else(|| ("Path".into(), OsString::new()));
        let mut path = OsString::from(bin_dir);
        if !old.is_empty() {
            path.push(";");
            path.push(old);
        }
        vars.insert("PATH".into(), (name, path));
        vars.into_values().collect()
    }

    /// A process's name as the unhooked-`claude` watcher compares it: its file's (`exe`),
    /// without `.exe`; `claude` for a `node` whose command line (`args`, the program first)
    /// runs Claude Code's CLI, as npm's `claude` does
    /// (`…\node_modules\@anthropic-ai\claude-code\cli.js`).
    pub fn comm<'a>(exe: &'a str, args: &[OsString]) -> &'a str {
        let name = match exe.split_at_checked(exe.len().saturating_sub(4)) {
            Some((name, ext)) if ext.eq_ignore_ascii_case(".exe") => name,
            _ => exe,
        };
        let cli = |arg: &OsString| {
            let arg = arg
                .to_string_lossy()
                .to_ascii_lowercase()
                .replace('\\', "/");
            arg.ends_with("/@anthropic-ai/claude-code/cli.js")
        };
        if name.eq_ignore_ascii_case("node") && args.iter().skip(1).any(cli) {
            return "claude";
        }
        name
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn os(values: &[&str]) -> Vec<OsString> {
            values.iter().map(OsString::from).collect()
        }

        /// Empty files at `names` under `root`.
        fn files(root: &Path, names: &[&str]) {
            for name in names {
                let file = root.join(name);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, "").unwrap();
            }
        }

        #[test]
        fn powershell_is_pwsh_when_on_path_else_windows_powershell() {
            let dir = tempfile::tempdir().unwrap();
            let (pwsh, windows) = (dir.path().join("7"), dir.path().join("v1.0"));
            files(
                dir.path(),
                &["7/pwsh.exe", "v1.0/powershell.exe", "cmd/cmd.exe"],
            );
            let path = |dirs: &[&Path]| std::env::join_paths(dirs).unwrap();
            let bin = Path::new("");
            let run = |dirs: &[&Path]| shell(TerminalShell::Default, &path(dirs), None, bin);
            let run = |dirs: &[&Path]| run(dirs).unwrap();
            let empty = dir.path().join("cmd");
            assert_eq!(
                run(&[&empty, &windows, &pwsh]),
                followed(pwsh.join("pwsh.exe"))
            );
            assert_eq!(
                run(&[&empty, &windows]),
                followed(windows.join("powershell.exe"))
            );
            let cmd = shell(TerminalShell::Cmd, &path(&[&windows, &empty]), None, bin).unwrap();
            assert_eq!(cmd, [empty.join("cmd.exe").into_os_string()]);
        }

        #[test]
        fn shells_not_on_path_are_the_ones_in_system32() {
            let root = Path::new(r"D:\Win");
            let system = root.join("System32");
            let none = OsStr::new("");
            let windows = system.join(r"WindowsPowerShell\v1.0\powershell.exe");
            let bin = Path::new("");
            let default = shell(TerminalShell::Default, none, Some(root.as_os_str()), bin);
            assert_eq!(default.unwrap(), followed(windows));
            let cmd = shell(TerminalShell::Cmd, none, Some(root.as_os_str()), bin).unwrap();
            assert_eq!(cmd, [system.join("cmd.exe").into_os_string()]);
            // Without `%SystemRoot%`: Windows' usual folder.
            let usual = Path::new(r"C:\Windows").join("System32").join("cmd.exe");
            let cmd = shell(TerminalShell::Cmd, none, None, bin).unwrap();
            assert_eq!(cmd, [usual.into_os_string()]);
        }

        #[test]
        fn relative_folders_of_path_are_skipped() {
            // A folder under the current one (the crate's), named relatively.
            let here = tempfile::Builder::new()
                .prefix(".hive-test-")
                .tempdir_in(".")
                .unwrap();
            let relative = Path::new(here.path().file_name().unwrap());
            assert!(relative.is_relative());
            files(relative, &["cmd.exe", "pwsh.exe"]);
            let path = std::env::join_paths([relative]).unwrap();
            let root = Some(OsStr::new("R"));
            let system = Path::new("R").join("System32");
            let bin = Path::new("");
            let cmd = shell(TerminalShell::Cmd, &path, root, bin).unwrap();
            assert_eq!(cmd, [system.join("cmd.exe").into_os_string()]);
            let default = shell(TerminalShell::Default, &path, root, bin).unwrap();
            let windows = system.join(r"WindowsPowerShell\v1.0\powershell.exe");
            assert_eq!(default, followed(windows));
        }

        /// PowerShell `program`, following its location with [`FOLLOW`].
        fn followed(program: PathBuf) -> Vec<OsString> {
            let args = ["-NoExit", "-Command", FOLLOW].map(OsString::from);
            [program.into_os_string()].into_iter().chain(args).collect()
        }

        #[test]
        fn git_bash_is_the_bash_two_folders_above_a_git_on_path() {
            let dir = tempfile::tempdir().unwrap();
            files(
                dir.path(),
                &["Other/cmd/git.exe", "Git/cmd/git.exe", "Git/bin/bash.exe"],
            );
            let (other, git) = (dir.path().join("Other/cmd"), dir.path().join("Git/cmd"));
            let path = std::env::join_paths([&other, &git]).unwrap();
            let bash = dir.path().join("Git").join("bin").join("bash.exe");
            assert_eq!(git_bash(&path), Some(bash.clone()));
            // It reads Hive's rc file, beside the bin folder.
            let bin = dir.path().join("hive").join("bin");
            let rc = dir.path().join("hive").join("shell").join("bashrc");
            assert_eq!(
                shell(TerminalShell::GitBash, &path, None, &bin).unwrap(),
                [
                    bash.into_os_string(),
                    "--rcfile".into(),
                    msys_path(&rc).into(),
                    "-i".into()
                ]
            );
            // Only a git without its bash: none.
            let none = std::env::join_paths([&other]).unwrap();
            assert_eq!(git_bash(&none), None);
            assert_eq!(
                shell(TerminalShell::GitBash, &none, None, &bin).unwrap_err(),
                "Git Bash was not found: no git.exe on PATH"
            );
        }

        #[test]
        fn git_bash_writes_a_drive_as_a_folder_and_slashes_between_names() {
            let msys = |path: &str| msys_path(Path::new(path));
            assert_eq!(msys(r"C:\Users\me\a b\bin"), "/c/Users/me/a b/bin");
            assert_eq!(msys(r"d:\x"), "/d/x");
            assert_eq!(msys("C:"), "/c");
            assert_eq!(msys(r"\\server\share\x"), "//server/share/x");
            assert_eq!(msys(r"1:\x"), "1:/x");
            assert_eq!(msys("/already/msys"), "/already/msys");
        }

        #[test]
        fn arguments_with_blanks_are_quoted() {
            let args = os(&[
                r"C:\Program Files\Git\bin\bash.exe",
                "--login",
                "a\tb",
                "-i",
            ]);
            assert_eq!(
                command_line(&args),
                "\"C:\\Program Files\\Git\\bin\\bash.exe\" --login \"a\tb\" -i"
            );
            assert_eq!(command_line(&os(&["cmd.exe"])), "cmd.exe");
            assert_eq!(command_line(&[]), "");
        }

        #[test]
        fn the_environment_is_the_services_with_the_terminals_over_it_and_the_bin_dir_first() {
            let pairs = |vars: &[(&str, &str)]| -> Vec<(OsString, OsString)> {
                vars.iter().map(|(k, v)| (k.into(), v.into())).collect()
            };
            let base = pairs(&[("Path", r"C:\W"), ("b", "1"), ("A", "0"), ("TERM", "x")]);
            let set = pairs(&[("term", "xterm-256color"), ("HIVE_TERMINAL_ID", "3")]);
            let env = environment(base, set, Path::new(r"C:\hive\bin"));
            let want = pairs(&[
                ("A", "0"),
                ("b", "1"),
                ("HIVE_BIN_DIR", "/c/hive/bin"),
                ("HIVE_TERMINAL_ID", "3"),
                ("Path", r"C:\hive\bin;C:\W"),
                ("term", "xterm-256color"),
            ]);
            assert_eq!(env, want);
            // No `PATH`, or an empty one: only the bin dir. (Vectors, as above: one
            // instantiation takes every path.)
            let bin = pairs(&[("HIVE_BIN_DIR", "/c/hive/bin"), ("Path", r"C:\hive\bin")]);
            let none = environment(Vec::new(), Vec::new(), Path::new(r"C:\hive\bin"));
            assert_eq!(none, bin);
            let empty = pairs(&[("PATH", "")]);
            let env = environment(empty, Vec::new(), Path::new(r"C:\hive\bin"));
            let bin = pairs(&[("HIVE_BIN_DIR", "/c/hive/bin"), ("PATH", r"C:\hive\bin")]);
            assert_eq!(env, bin);
        }

        #[test]
        fn a_process_name_drops_its_exe() {
            let comm = |exe| comm(exe, &[]);
            assert_eq!(comm("claude.exe"), "claude");
            assert_eq!(comm("PING.EXE"), "PING");
            assert_eq!(comm("claude"), "claude");
            assert_eq!(comm("exe"), "exe");
            assert_eq!(comm(".exe"), "");
            // Not cut inside a character.
            assert_eq!(comm("aé.ex"), "aé.ex");
        }

        #[test]
        fn a_node_running_claude_codes_cli_is_claude() {
            let npm =
                r"C:\Users\me\AppData\Roaming\npm\node_modules\@Anthropic-AI\claude-code\cli.js";
            let node = os(&[r"C:\Program Files\nodejs\node.exe", npm, "--resume"]);
            assert_eq!(comm("node.exe", &node), "claude");
            assert_eq!(comm("NODE.EXE", &node), "claude");
            // Given with either separator, after node's own options.
            let options = os(&[
                "node",
                "--no-warnings",
                "/n/@anthropic-ai/claude-code/CLI.js",
            ]);
            assert_eq!(comm("node", &options), "claude");
            // Another script, another package, or the CLI given only as node's program.
            let other = os(&["node", r"C:\n\@anthropic-ai\claude-code\other.js"]);
            assert_eq!(comm("node.exe", &other), "node");
            let package = os(&["node", r"C:\n\@acme\claude-code\cli.js"]);
            assert_eq!(comm("node.exe", &package), "node");
            assert_eq!(comm("node.exe", &os(&[npm])), "node");
            // Only a node.
            assert_eq!(comm("deno.exe", &node), "deno");
        }
    }
}

#[cfg(unix)]
async fn feed(mut pty: OwnedWritePty, mut input: Typed) {
    while let Some(input) = input.recv().await {
        // A dead PTY fails every write; the loop ends when the terminal is dropped.
        let _ = match input {
            Input::Data(bytes) => pty.write_all(&bytes).await.map_err(|_| ()),
            Input::Resize { cols, rows } => pty.resize(Size::new(rows, cols)).map_err(|_| ()),
        };
    }
}

/// Ends every process group in the given sessions: SIGHUP, then SIGKILL for whatever is still
/// alive after [`GRACE`]. Returns once they are gone, or [`KILL_WAIT`] after the SIGKILL, saying
/// which are still there then.
#[cfg(unix)]
pub async fn end_sessions(sessions: &[i32]) {
    signal(&in_sessions(sessions).await, Signal::SIGHUP);
    let _ = gone(sessions, GRACE).await;
    signal(&in_sessions(sessions).await, Signal::SIGKILL);
    let _ = gone(sessions, KILL_WAIT).await;
    eprint!("{}", left_message(&in_sessions(sessions).await));
}

/// Waits until no process is left in `sessions`, at most `wait`.
#[cfg(unix)]
async fn gone(sessions: &[i32], wait: Duration) -> Result<(), tokio::time::error::Elapsed> {
    tokio::time::timeout(wait, async {
        while !in_sessions(sessions).await.is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
}

/// What is said (a line) of the processes still in a terminal's session once [`end_sessions`]
/// gave up on them; nothing when there are none.
#[cfg(unix)]
fn left_message(left: &[procs::Proc]) -> String {
    let named: Vec<String> = (left.iter())
        .map(|p| format!("{} ({})", p.pid, p.comm))
        .collect();
    match named.is_empty() {
        true => String::new(),
        false => format!(
            "hive: warning: a terminal's processes are still running after SIGKILL: {}\n",
            named.join(", ")
        ),
    }
}

/// The processes in `sessions`, read from `/proc` on a blocking thread (9.13).
#[cfg(unix)]
async fn in_sessions(sessions: &[i32]) -> Vec<procs::Proc> {
    let all = tokio::task::spawn_blocking(|| procs::list(procs::Source::System)).await;
    let all = all.unwrap_or_default().into_iter();
    all.filter(|p| sessions.contains(&p.session)).collect()
}

#[cfg(unix)]
fn signal(procs: &[procs::Proc], signal: Signal) {
    for proc in procs {
        let _ = killpg(Pid::from_raw(proc.pgrp), signal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How `script`, run by `sh` in a session of its own (its PTY's), ended under
    /// [`end_sessions`], once it printed `ready`; none of its processes is left when that returns
    /// (a killed one not yet waited for is a zombie, which is no process of the session).
    #[cfg(unix)]
    async fn ended(script: &str) -> std::process::ExitStatus {
        use tokio::io::AsyncReadExt as _;
        let (mut pty, pts) = pty_process::open().unwrap();
        let mut child = pty_process::Command::new("sh")
            .args(["-c", script])
            .spawn(pts)
            .unwrap();
        let session = child.id().unwrap() as i32;
        let mut said = Vec::new();
        while !String::from_utf8_lossy(&said).contains("ready") {
            let mut buf = [0; 256];
            let read = tokio::time::timeout(Duration::from_secs(10), pty.read(&mut buf)).await;
            let n = read.unwrap().unwrap();
            assert!(n > 0, "{said:?}");
            said.extend_from_slice(&buf[..n]);
        }
        // Read to the end, as the service does: macOS holds a process exiting with output its
        // terminal still has to write.
        let drain = tokio::spawn(async move {
            let mut buf = [0; 256];
            while matches!(pty.read(&mut buf).await, Ok(n) if n > 0) {}
        });
        end_sessions(&[session]).await;
        let left = in_sessions(&[session]).await;
        assert!(left.is_empty(), "{left:?}");
        let status = tokio::time::timeout(Duration::from_secs(10), child.wait()).await;
        drain.abort();
        status.unwrap().unwrap()
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_session_that_ignores_the_hangup_is_killed_and_gone_once_it_is_ended() {
        use std::os::unix::process::ExitStatusExt as _;
        // Only the SIGKILL after the grace period ends it.
        let status = ended("trap '' HUP; echo ready; exec sleep 30").await;
        assert_eq!(status.signal(), Some(Signal::SIGKILL as i32));
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_session_that_ends_on_its_hangup_is_given_the_grace_period() {
        // Its `sleep` hung up, it takes a moment to end on its own, well within [`GRACE`].
        let script = "trap 'sleep 0.3; exit 3' HUP; echo ready; while :; do sleep 1; done";
        assert_eq!(ended(script).await.code(), Some(3));
    }

    #[cfg(unix)]
    #[test]
    fn the_processes_left_after_the_kill_are_named_and_none_says_nothing() {
        let proc = |pid, comm: &str| procs::Proc {
            pid,
            pgrp: pid,
            session: 7,
            comm: comm.into(),
        };
        assert_eq!(left_message(&[]), "");
        let said = "hive: warning: a terminal's processes are still running after SIGKILL: \
            7 (fish), 9 (sleep)\n";
        let left = [proc(7, "fish"), proc(9, "sleep")];
        assert_eq!(left_message(&left), said);
    }

    // Only a terminal's spawn makes one (12.5.3 on Windows).
    #[cfg(unix)]
    #[test]
    fn last_output_is_shared_by_its_clones() {
        let last = LastOutput::new();
        let pump = last.clone();
        let started = last.get();
        std::thread::sleep(Duration::from_millis(5));
        pump.touch();
        assert!(last.get() >= started + Duration::from_millis(5));
        assert!(last.get() <= Instant::now());
    }

    #[cfg(unix)]
    #[test]
    fn a_pty_shortage_is_named() {
        let fail = |code| {
            let open = move || Err(std::io::Error::from_raw_os_error(code).into());
            let shell = hive_protocol::TerminalShell::Default;
            spawn_on(open, 1, "/w", (80, 24), Path::new("/b"), &[], shell).err()
        };
        let err = fail(nix::libc::ENXIO).unwrap();
        let want = "cannot start a terminal in /w: no pseudo-terminal is left: ";
        assert!(err.starts_with(want), "{err}");
        #[cfg(target_os = "macos")]
        assert!(err.contains("kern.tty.ptmx_max"), "{err}");
        // Any other error as it is.
        let emfile = std::io::Error::from_raw_os_error(nix::libc::EMFILE);
        let err = fail(nix::libc::EMFILE).unwrap();
        assert_eq!(err, format!("cannot start a terminal in /w: {emfile}"));
    }

    /// Whether `fd` is closed in a process it spawns.
    #[cfg(unix)]
    fn close_on_exec(fd: impl std::os::fd::AsFd) -> bool {
        use nix::fcntl::{FcntlArg, FdFlag, fcntl};
        let flags = FdFlag::from_bits_retain(fcntl(fd, FcntlArg::F_GETFD).unwrap());
        flags.contains(FdFlag::FD_CLOEXEC)
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_ptys_ends_are_never_given_to_a_process_spawned_meanwhile() {
        let (pty, pts) = open_pty().unwrap();
        assert!(close_on_exec(&pty) && close_on_exec(&pts));
        // A program that reports the terminals it got besides its 0, 1 and 2 runs again and
        // again while PTYs are opened (R32.5.9's experiment): it never gets one.
        const RUNS: usize = 100;
        let runs = Arc::new(AtomicUsize::new(0));
        let counted = runs.clone();
        let spawner = std::thread::spawn(move || {
            let ttys = r#"for f in /dev/fd/*; do n=${f##*/}; [ "$n" -gt 2 ] && [ -t "$n" ] && echo "$n"; done"#;
            let got: Vec<String> = (0..RUNS)
                .map(|_| {
                    let run = std::process::Command::new("/bin/sh")
                        .args(["-c", ttys])
                        .stdin(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .output()
                        .unwrap();
                    counted.fetch_add(1, Ordering::Relaxed);
                    String::from_utf8_lossy(&run.stdout).into_owned()
                })
                .collect();
            got
        });
        // Bounded by a count too, so a spawner that stops early never keeps this going.
        for _ in 0..1_000_000 {
            if runs.load(Ordering::Relaxed) == RUNS {
                break;
            }
            drop(open_pty().unwrap());
        }
        let got = spawner.join().unwrap();
        assert!(got.iter().all(String::is_empty), "{got:?}");
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn input_a_program_does_not_read_is_refused_past_one_frame_never_dropped() {
        use nix::sys::termios::{SetArg, cfmakeraw, tcgetattr, tcsetattr};
        use std::io::Read;
        assert_eq!(INPUT_CAP, 4 * 1024 * 1024);
        let (pty, pts) = open_pty().unwrap();
        // Raw, as a full-screen program sets it: nothing echoed, and the PTY takes no more once
        // its input buffer is full.
        let mut raw = tcgetattr(&pts).unwrap();
        cfmakeraw(&mut raw);
        tcsetattr(&pts, SetArg::TCSANOW, &raw).unwrap();
        let (_output, writer) = pty.into_split();
        let (typing, typed) = typing();
        let fed = tokio::spawn(feed(writer, typed));
        // One whole frame goes (more than the PTY's buffer takes, so it is never all written).
        typing
            .send(Input::Data(Bytes::from(vec![b'x'; INPUT_CAP])))
            .unwrap();
        // The program reads none of it: it stays queued, all of it, and no more is taken.
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(typing.queued(), INPUT_CAP + INPUT_ENTRY);
        assert_eq!(typing.send(Input::Data("y".into())), Err(INPUT_REFUSED));
        // Nothing typed is no input, and resizes are not queued: however many, the queue holds
        // no more (32.8p).
        for cols in 80..1080 {
            typing.send(Input::Data(Bytes::new())).unwrap();
            typing.send(Input::Resize { cols, rows: 20 }).unwrap();
        }
        assert_eq!(typing.queued(), INPUT_CAP + INPUT_ENTRY);
        // The program reads it all: the queue empties, the last size applies, and input goes
        // again.
        let mut reading =
            std::fs::File::from(std::os::fd::AsFd::as_fd(&pts).try_clone_to_owned().unwrap());
        let read = tokio::task::spawn_blocking(move || {
            let mut all = vec![0; INPUT_CAP];
            reading.read_exact(&mut all).map(|()| all)
        });
        let all = tokio::time::timeout(Duration::from_secs(20), read).await;
        let all = all.unwrap().unwrap().unwrap();
        assert!(all.iter().all(|&b| b == b'x'));
        // Looked at every 10 ms (once at least: it may be empty already), for 20 s at most; the
        // writing task runs on another of the runtime's threads meanwhile.
        let looks = (0..2000).take_while(|_| {
            let left = typing.queued();
            std::thread::sleep(Duration::from_millis(10));
            left != 0
        });
        assert!(looks.count() < 2000, "{} still queued", typing.queued());
        let size = || {
            let mut size = nix::libc::winsize {
                ws_row: 0,
                ws_col: 0,
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            let fd = std::os::fd::AsRawFd::as_raw_fd(&pts);
            // SAFETY: `TIOCGWINSZ` writes one `winsize` to the pointer given, a live one.
            unsafe { nix::libc::ioctl(fd, nix::libc::TIOCGWINSZ, &mut size) };
            (size.ws_col, size.ws_row)
        };
        let looks = (0..2000).take_while(|_| {
            let now = size();
            std::thread::sleep(Duration::from_millis(10));
            now != (1079, 20)
        });
        assert!(looks.count() < 2000, "{:?}", size());
        assert_eq!(typing.send(Input::Data("y".into())), Ok(()));
        drop(typing);
        tokio::time::timeout(Duration::from_secs(20), fed)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn the_input_queue_charges_each_input_keeps_one_size_and_holds_no_read_buffer() {
        let (typing, mut typed) = typing();
        // Each input costs its bytes and `INPUT_ENTRY`; nothing typed costs nothing.
        typing.send(Input::Data("ab".into())).unwrap();
        typing.send(Input::Data(Bytes::new())).unwrap();
        assert_eq!(typing.queued(), 2 + INPUT_ENTRY);
        // A copy is queued: a byte of a connection's read buffer never keeps the whole buffer.
        let buffer = Bytes::from(vec![b'c'; 4096]);
        typing.send(Input::Data(buffer.slice(..1))).unwrap();
        assert!(buffer.is_unique());
        assert_eq!(typing.queued(), 3 + 2 * INPUT_ENTRY);
        // Sizes asked while it waits: only the last is taken, before the typing still queued.
        for cols in 1..=50 {
            typing.send(Input::Resize { cols, rows: 9 }).unwrap();
        }
        let next = typed.recv().await;
        assert!(matches!(next, Some(Input::Resize { cols: 50, rows: 9 })));
        assert!(matches!(typed.recv().await, Some(Input::Data(b)) if b == "ab"));
        // What was taken before counts no more once the next is asked for.
        assert!(matches!(typed.recv().await, Some(Input::Data(b)) if b == "c"));
        assert_eq!(typing.queued(), 1 + INPUT_ENTRY);
        // A size asked while it waits for input is taken at once.
        {
            let waiting = typed.recv();
            tokio::pin!(waiting);
            let idle = tokio::time::timeout(Duration::from_millis(20), &mut waiting).await;
            assert!(idle.is_err());
            typing.send(Input::Resize { cols: 7, rows: 3 }).unwrap();
            let next = tokio::time::timeout(Duration::from_secs(5), waiting).await;
            assert!(matches!(next, Ok(Some(Input::Resize { cols: 7, rows: 3 }))));
        }
        assert_eq!(typing.queued(), 0);
        // Its end gone, input sent counts nothing; and it ends once its sender is dropped.
        drop(typed);
        typing.send(Input::Data("lost".into())).unwrap();
        assert_eq!(typing.queued(), 0);
        let (typing, mut typed) = super::typing();
        drop(typing);
        assert!(typed.recv().await.is_none());
    }

    /// Whether `send` is still waiting for acknowledgements.
    async fn waits(send: &mut std::pin::Pin<&mut impl Future<Output = bool>>) -> bool {
        tokio::time::timeout(Duration::from_millis(50), send.as_mut())
            .await
            .is_err()
    }

    /// Whether `send` returns true without waiting for acknowledgements (bounded, so a
    /// mutant that always waits fails instead of hanging).
    async fn flows(send: impl Future<Output = bool>) -> bool {
        tokio::time::timeout(Duration::from_secs(5), send)
            .await
            .unwrap_or(false)
    }

    #[tokio::test]
    async fn output_pauses_above_the_high_water_and_resumes_under_the_low_water() {
        let (frames, mut queued) = mpsc::unbounded_channel();
        let output = Output::new(7, frames, false);
        let app = output.clone();
        // The app's writer, which writes what this test takes from its queue.
        let writer = output.queue();
        // Up to the high water mark, output flows.
        assert!(flows(output.send(&vec![b'y'; HIGH_WATER - 1])).await);
        assert!(flows(output.send(b"y")).await);
        // One byte more and the terminal waits, with that byte already queued.
        let send = output.send(b"!");
        tokio::pin!(send);
        assert!(waits(&mut send).await);
        let sizes: Vec<usize> = std::iter::from_fn(|| queued.try_recv().ok())
            .map(|frame| {
                assert_eq!(frame.channel, 7);
                frame.payload.len()
            })
            .collect();
        assert_eq!(sizes, [HIGH_WATER - 1, 1, 1]);
        writer.written(sizes.iter().sum());
        // Down to the low water mark it still waits (no flapping at the high one).
        app.ack(u32::try_from(HIGH_WATER + 1 - LOW_WATER).unwrap());
        assert!(waits(&mut send).await);
        app.ack(1);
        assert!(flows(send).await);
        // Acknowledging more than was sent counts as everything.
        app.ack(u32::MAX);
        assert!(flows(output.send(&vec![b'y'; HIGH_WATER])).await);
    }

    /// The driving app caught up: its writer wrote everything queued for it, and its screen
    /// shows it all.
    fn caught_up(output: &Output) {
        output.queue().written(usize::MAX);
        output.ack(u32::MAX);
    }

    #[tokio::test]
    async fn the_driver_is_paced_by_what_its_queue_holds_whatever_it_acknowledges() {
        let (frames, mut queued) = mpsc::unbounded_channel();
        let output = Output::new(7, frames, false);
        let writer = output.queue();
        // An app that acknowledges everything and writes nothing: its queue holds the window.
        assert!(flows(output.send(&vec![b'y'; HIGH_WATER])).await);
        output.ack(u32::MAX);
        assert_eq!(writer.queued(), HIGH_WATER);
        let send = output.send(b"!");
        tokio::pin!(send);
        assert!(waits(&mut send).await);
        output.ack(u32::MAX);
        assert!(waits(&mut send).await);
        // Its writer writes some: down to the low water mark it still waits.
        writer.written(HIGH_WATER + 1 - LOW_WATER);
        assert!(waits(&mut send).await);
        writer.written(1);
        assert!(flows(send).await);
        // Written past what it holds counts as everything; the frames were all queued.
        writer.written(usize::MAX);
        assert_eq!(writer.queued(), 0);
        assert_eq!(std::iter::from_fn(|| queued.try_recv().ok()).count(), 2);
        // Another app attached gets a count of its own (its replay in it): the one before's
        // writer lowers its own only.
        let (frames, _kept) = mpsc::unbounded_channel();
        let kept = Output::new(3, frames.clone(), true);
        assert!(flows(kept.send(b"abc")).await);
        let before = kept.queue();
        let (again, requeued) = mpsc::unbounded_channel();
        // Its count is given before any of the replay is queued, all of the replay in it, so
        // its writer never writes a byte it does not count down.
        let registered = std::cell::RefCell::new(None);
        let register = |queue: Queue| {
            assert!(requeued.is_empty());
            *registered.borrow_mut() = Some(queue);
        };
        assert!(kept.reattach(again.clone(), (3, 1), &register));
        assert_eq!(requeued.len(), 1);
        let after = registered.take().unwrap();
        assert_eq!((before.queued(), after.queued()), (3, 2));
        before.written(3);
        assert_eq!((before.queued(), after.queued()), (0, 2));
        // Attached already by this app: nothing replayed, its count as it was.
        assert!(kept.reattach(again.clone(), (3, 0), &drop));
        assert_eq!((requeued.len(), kept.queue().queued()), (1, 2));
        // Detached, it counts nothing: a pump waiting on the gone app's queue goes on.
        assert!(flows(kept.send(&vec![b'z'; HIGH_WATER - 2])).await);
        let send = kept.send(b"!");
        tokio::pin!(send);
        assert!(waits(&mut send).await);
        kept.ack(u32::MAX);
        assert!(waits(&mut send).await);
        kept.detach(&again);
        assert!(flows(send).await);
        assert_eq!(kept.queue().queued(), 0);
    }

    #[test]
    fn the_water_marks_are_the_task_defaults() {
        // 9.19's defaults (pending human review): the app's 64 KiB batches stay under the low one.
        assert_eq!((HIGH_WATER, LOW_WATER), (524_288, 131_072));
    }

    #[tokio::test]
    async fn output_to_a_gone_app_fails() {
        let (frames, queued) = mpsc::unbounded_channel();
        drop(queued);
        assert!(!Output::new(1, frames, false).send(b"x").await);
    }

    #[tokio::test]
    async fn a_kept_output_keeps_its_last_mebibyte_and_never_waits_once_detached() {
        let (frames, mut queued) = mpsc::unbounded_channel();
        let output = Output::new(3, frames.clone(), true);
        // Attached, the window applies as to any terminal, and the ring fills too.
        assert!(flows(output.send(&vec![b'a'; HIGH_WATER])).await);
        let send = output.send(b"b");
        tokio::pin!(send);
        assert!(waits(&mut send).await);
        // Another connection's queue going does not detach it.
        let (other, _other_queued) = mpsc::unbounded_channel();
        output.detach(&other);
        assert!(waits(&mut send).await);
        // Its app going does: the waiting pump goes on, and nothing more is queued.
        output.detach(&frames);
        assert!(flows(send).await);
        let sent = std::iter::from_fn(|| queued.try_recv().ok()).count();
        assert_eq!(sent, 2);
        output.control(&hive_protocol::Control::CloseTerminal);
        // Detached, the program writes on past the window and the ring keeps the last 1 MiB.
        for byte in *b"cde" {
            assert!(flows(output.send(&vec![byte; RING])).await);
        }
        assert!(queued.try_recv().is_err());
        let total = (HIGH_WATER + 1 + 3 * RING) as u64;
        let span = output.kept(|ring| (ring.start(), ring.end()));
        assert_eq!(span, Some((total - RING as u64, total)));
        let held = output
            .kept(|ring| ring.since(ring.start()))
            .flatten()
            .unwrap();
        assert_eq!(held, vec![b'e'; RING]);
        // Attached again (26.16) by an app that has it all: nothing replayed, and output
        // reaches the new app, under the window afresh.
        let (again, mut requeued) = mpsc::unbounded_channel();
        assert!(output.reattach(again, (3, total), &drop));
        assert!(flows(output.send(&vec![b'f'; HIGH_WATER])).await);
        output.control(&hive_protocol::Control::CloseTerminal);
        let send = output.send(b"g");
        tokio::pin!(send);
        assert!(waits(&mut send).await);
        let kinds: Vec<_> = std::iter::from_fn(|| requeued.try_recv().ok())
            .map(|frame| (frame.kind, frame.channel))
            .collect();
        let terminal = (hive_protocol::FrameType::Terminal, 3);
        let control = (hive_protocol::FrameType::Control, 3);
        assert_eq!(kinds, [terminal, control, terminal]);
        // A kept terminal whose app's queue is gone writes on into its ring.
        drop(requeued);
        assert!(flows(output.send(b"h")).await);
        assert_eq!(output.kept(Ring::end), Some(total + HIGH_WATER as u64 + 2));
    }

    /// What `queued` holds: each frame's channel, then its terminal bytes or its control message.
    fn replayed(
        queued: &mut mpsc::UnboundedReceiver<Frame>,
    ) -> Vec<(u32, Result<Vec<u8>, hive_protocol::Control>)> {
        std::iter::from_fn(|| queued.try_recv().ok())
            .map(|frame| match frame.kind {
                hive_protocol::FrameType::Terminal => (frame.channel, Ok(frame.payload.to_vec())),
                _ => (frame.channel, Err(frame.to_control().unwrap())),
            })
            .collect()
    }

    #[tokio::test]
    async fn a_reattached_output_gets_what_its_app_missed_or_a_reset_and_the_whole_ring() {
        let (frames, _queued) = mpsc::unbounded_channel();
        let output = Output::new(5, frames.clone(), true);
        output.detach(&frames);
        // 1 MiB and 100 KiB written: the ring holds offsets 100 KiB to 1 MiB + 100 KiB.
        let over = 100 * 1024;
        let written: Vec<u8> = (0..RING + over).map(|i| (i % 251) as u8).collect();
        assert!(flows(output.send(&written)).await);
        let (start, end) = (over as u64, (RING + over) as u64);
        let attach = |from: u64| {
            let (app, mut queued) = mpsc::unbounded_channel();
            assert!(output.reattach(app.clone(), (5, from), &drop));
            output.detach(&app);
            replayed(&mut queued)
        };
        // Inside the ring: only the missing bytes, in frames of at most 64 KiB, on its channel.
        let from = end - 70 * 1024;
        let frames = attach(from);
        assert_eq!(frames.len(), 2);
        let sizes: Vec<_> = (frames.iter())
            .map(|(channel, bytes)| (*channel, bytes.as_ref().unwrap().len()))
            .collect();
        assert_eq!(sizes, [(5, 64 * 1024), (5, 6 * 1024)]);
        let bytes: Vec<u8> = frames.into_iter().flat_map(|(_, b)| b.unwrap()).collect();
        assert_eq!(bytes, written[usize::try_from(from).unwrap()..]);
        // At its edges: from its first byte, everything; from its end, nothing.
        let all: Vec<u8> = (attach(start).into_iter())
            .flat_map(|(_, b)| b.unwrap())
            .collect();
        assert_eq!(all, written[over..]);
        assert_eq!(attach(end), []);
        // Outside it, before its start or past its end: a reset, then the whole ring.
        for from in [0, start - 1, end + 1] {
            let mut frames = attach(from).into_iter();
            let reset = hive_protocol::Control::TerminalReset { offset: start };
            assert_eq!(frames.next(), Some((5, Err(reset))));
            let all: Vec<u8> = frames.flat_map(|(_, b)| b.unwrap()).collect();
            assert_eq!(all, written[over..]);
        }
        // The replay counts against the window: past the high water, the program waits.
        let (app, mut queued) = mpsc::unbounded_channel();
        assert!(output.reattach(app.clone(), (5, 0), &drop));
        let send = output.send(b"x");
        tokio::pin!(send);
        assert!(waits(&mut send).await);
        output.queue().written(RING + 1);
        output.ack(u32::try_from(RING).unwrap());
        assert!(flows(send).await);
        let last = replayed(&mut queued).pop();
        assert_eq!(last, Some((5, Ok(b"x".to_vec()))));
        // Attached already by this app: nothing is replayed, the window stays.
        assert!(output.reattach(app.clone(), (5, 0), &drop));
        assert!(queued.try_recv().is_err());
        assert_eq!(output.pace.borrow().unacked, 1);
        assert!(flows(output.send(b"y")).await);
        assert_eq!(replayed(&mut queued), [(5, Ok(b"y".to_vec()))]);
        // A takeover's app attaching before the replaced one detached, on the channel it knows
        // the terminal by (29.13): it gets the replay there, and the late detach leaves it
        // attached.
        let (new, mut new_queued) = mpsc::unbounded_channel();
        let from = end + 2 - 1;
        assert!(output.reattach(new.clone(), (9, from), &drop));
        assert_eq!(replayed(&mut new_queued), [(9, Ok(b"y".to_vec()))]);
        assert_eq!(output.pace.borrow().unacked, 1);
        output.detach(&app);
        assert!(flows(output.send(b"z")).await);
        output.control(&hive_protocol::Control::CloseTerminal);
        assert_eq!(
            replayed(&mut new_queued),
            [
                (9, Ok(b"z".to_vec())),
                (9, Err(hive_protocol::Control::CloseTerminal))
            ]
        );
        assert!(queued.try_recv().is_err());
    }

    #[tokio::test]
    async fn an_output_that_is_not_kept_has_no_ring_and_stops_without_its_app() {
        let (frames, queued) = mpsc::unbounded_channel();
        let output = Output::new(1, frames.clone(), false);
        // Nothing to reattach: it is not taken by another app.
        let (other, mut other_queued) = mpsc::unbounded_channel();
        assert!(!output.reattach(other, (1, 0), &drop));
        assert!(other_queued.try_recv().is_err());
        assert_eq!(output.kept(Ring::end), None);
        drop(queued);
        assert!(!output.send(b"x").await);
        output.detach(&frames);
        assert!(!output.send(b"x").await);
    }

    #[test]
    fn path_command_quotes_the_directory_for_fish() {
        assert_eq!(
            path_command(Path::new("/d/hive/bin")),
            "set -gx PATH '/d/hive/bin' $PATH"
        );
        assert_eq!(
            path_command(Path::new("/it's a\\dir")),
            r"set -gx PATH '/it\'s a\\dir' $PATH"
        );
    }

    #[tokio::test]
    async fn a_watcher_gets_what_its_window_holds_and_a_reset_when_left_behind() {
        let (frames, mut driver) = mpsc::unbounded_channel();
        let output = Output::new(1, frames, false);
        let (to_watcher, mut watched) = mpsc::unbounded_channel();
        let queued = Arc::new(AtomicUsize::new(0));
        let watcher = |queued: &Arc<AtomicUsize>| Watcher {
            key: 9,
            frames: to_watcher.clone(),
            channel: 4,
            queued: queued.clone(),
        };
        // No ring: nothing to watch.
        assert!(!output.watch(watcher(&queued), 0));
        output.ring();
        output.ring();
        assert!(flows(output.send(b"hello")).await);
        // From the start (past the end: from the end): what the ring holds, on its channel.
        assert!(output.watch(watcher(&queued), 0));
        let frame = watched.try_recv().unwrap();
        assert_eq!((frame.channel, &frame.payload[..]), (4, &b"hello"[..]));
        assert_eq!(queued.load(Ordering::Relaxed), 5);
        assert!(output.watch(watcher(&queued), 99));
        assert!(watched.try_recv().is_err());
        // A watcher that reads nothing never slows the driver: its own window fills, its queue
        // holds at most that, and the PTY goes on as the driver acknowledges.
        let chunk = vec![b'x'; 64 * 1024];
        for _ in 0..(RING / chunk.len() + 16) {
            assert!(flows(output.send(&chunk)).await);
            caught_up(&output);
        }
        while driver.try_recv().is_ok() {}
        let mut sent = 0;
        while let Ok(frame) = watched.try_recv() {
            sent += frame.payload.len();
        }
        // Its window counts what its queue holds unwritten: the "hello" too.
        assert_eq!(sent, WINDOW - 5);
        assert_eq!(queued.load(Ordering::Relaxed), WINDOW);
        // Its queue written and its screen caught up: left behind, it is reset to the last
        // window the ring holds.
        queued.store(0, Ordering::Relaxed);
        output.watched(9, u32::MAX);
        let reset = watched.try_recv().unwrap().to_control().unwrap();
        let end = (5 + (RING / chunk.len() + 16) * chunk.len()) as u64;
        let offset = end - WINDOW as u64;
        assert_eq!(reset, hive_protocol::Control::TerminalReset { offset });
        let mut sent = 0;
        while let Ok(frame) = watched.try_recv() {
            assert_eq!(frame.channel, 4);
            sent += frame.payload.len();
        }
        assert_eq!(sent, WINDOW);
        // Stopped: nothing more; another watcher goes on.
        let (to_other, mut other) = mpsc::unbounded_channel();
        let another = Watcher {
            key: 7,
            frames: to_other,
            channel: 2,
            queued: Arc::default(),
        };
        assert!(output.watch(another, u64::MAX));
        output.unwatch(9);
        assert!(flows(output.send(b"more")).await);
        output.watched(9, u32::MAX);
        assert!(watched.try_recv().is_err());
        let frame = other.try_recv().unwrap();
        assert_eq!((frame.channel, &frame.payload[..]), (2, &b"more"[..]));
    }

    #[tokio::test]
    async fn a_driver_is_sent_what_its_watch_was_not_or_a_reset_past_the_ring() {
        let (frames, _app) = mpsc::unbounded_channel();
        // No ring: nobody may drive it but its app.
        let plain = Output::new(1, frames.clone(), false);
        let (to, _to_rx) = mpsc::unbounded_channel();
        let driver = |frames: &mpsc::UnboundedSender<Frame>| Driver {
            key: 9,
            frames: frames.clone(),
            channel: 3,
        };
        assert!(!plain.drive(driver(&to), None, &drop));
        // Watched from the start, then handed over: what its window had no room for comes.
        let output = Output::new(1, frames, true);
        let (watching, mut watched) = mpsc::unbounded_channel();
        let watcher = Watcher {
            key: 9,
            frames: watching.clone(),
            channel: 3,
            queued: Arc::default(),
        };
        assert!(output.watch(watcher, 0));
        let chunk = vec![b'x'; 64 * 1024];
        for _ in 0..12 {
            assert!(flows(output.send(&chunk)).await);
            caught_up(&output);
        }
        let mut sent = 0;
        while let Ok(frame) = watched.try_recv() {
            sent += frame.payload.len();
        }
        // Another watcher goes on watching once it is driven.
        let (other, mut others) = mpsc::unbounded_channel();
        let another = Watcher {
            key: 7,
            frames: other,
            channel: 5,
            queued: Arc::default(),
        };
        assert!(output.watch(another, u64::MAX));
        assert!(output.drive(driver(&watching), None, &drop));
        assert!(flows(output.send(b"on")).await);
        caught_up(&output);
        let frame = others.try_recv().unwrap();
        assert_eq!((frame.channel, &frame.payload[..]), (5, &b"on"[..]));
        let mut replayed = 0;
        while let Ok(frame) = watched.try_recv() {
            assert_eq!(frame.channel, 3);
            replayed += frame.payload.len();
        }
        assert_eq!(sent + replayed, 12 * chunk.len() + 2);
        // Driven by another app: the one that drove watches from the end, beside the others.
        let (next, _next_rx) = mpsc::unbounded_channel();
        let was = Watcher {
            key: 9,
            frames: watching.clone(),
            channel: 3,
            queued: Arc::default(),
        };
        let other = Driver {
            key: 11,
            frames: next,
            channel: 6,
        };
        assert!(output.drive(other, Some(was), &drop));
        while others.try_recv().is_ok() {}
        while watched.try_recv().is_ok() {}
        // A chunk large enough not to wait for their queues.
        assert!(flows(output.send(&chunk)).await);
        caught_up(&output);
        assert_eq!(others.try_recv().unwrap().channel, 5);
        assert_eq!(watched.try_recv().unwrap().channel, 3);
        // Behind the ring's start when handed over: a reset, then the whole ring.
        let (frames, _app) = mpsc::unbounded_channel();
        let behind = Output::new(1, frames, true);
        let (late, mut late_rx) = mpsc::unbounded_channel();
        let watcher = Watcher {
            key: 9,
            frames: late.clone(),
            channel: 3,
            queued: Arc::new(AtomicUsize::new(usize::MAX / 2)),
        };
        assert!(behind.watch(watcher, 0));
        for _ in 0..(RING / chunk.len() + 4) {
            assert!(flows(behind.send(&chunk)).await);
            caught_up(&behind);
        }
        // Its count is given before any of the replay is queued (only the reset is), with all of
        // the replay in it (32.8p).
        let register = |queue: Queue| assert_eq!((late_rx.len(), queue.queued()), (1, RING));
        assert!(behind.drive(driver(&late), None, &register));
        assert!(late_rx.len() > 1);
        let first = late_rx.try_recv().unwrap().to_control().unwrap();
        assert!(
            matches!(first, hive_protocol::Control::TerminalReset { .. }),
            "{first:?}"
        );
    }
}

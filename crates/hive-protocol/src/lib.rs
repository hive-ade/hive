//! Wire protocol between the Hive app, the `hive` service and the CLI.
//!
//! Every message is a frame `[type: u8][channel: u32][length: u32][payload]`,
//! big-endian. Control frames carry one JSON [`Control`] message; terminal
//! frames carry raw PTY bytes; data frames carry the bytes of a file read
//! (`ReadFile`, on the request's `id` as channel). Channel 0 is the connection
//! itself; terminals use channels from 1 up.

use std::collections::BTreeMap;

use bytes::{Buf, BufMut, Bytes, BytesMut};
use serde::{Deserialize, Serialize};
use tokio_util::codec::{Decoder, Encoder};

pub mod element;
pub mod keymap;
pub mod multiplayer;
pub mod plugin;
pub mod servers;
pub mod theme;

/// Bumped on every incompatible change to frames or control messages.
pub const PROTOCOL_VERSION: u32 = 1;

/// Largest payload accepted in either direction.
pub const MAX_PAYLOAD: usize = 4_194_304; // 4 MiB
/// The most bytes of a prompt Hive edits (38.11): even as JSON's six bytes a character, one message
/// stays within [`MAX_PAYLOAD`].
pub const PROMPT_LIMIT: usize = 512 * 1024;

/// The variable a terminal's processes inherit, that names the terminal (37.7,
/// `hive::resources`). The app and the service drop it from their own environment as they start
/// (a Hive opened from a Hive terminal), so nothing else they run has it.
pub const TERMINAL_KEY: &str = "HIVE_TERMINAL_KEY";

const HEADER_LEN: usize = 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameType {
    Control = 0,
    Terminal = 1,
    /// A file's bytes (24.2): the answer to `ReadFile` whose `id` is the channel, sent
    /// after its `FileRange`.
    Data = 2,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub kind: FrameType,
    pub channel: u32,
    pub payload: Bytes,
}

#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    #[error("frame payload of {0} bytes exceeds the limit of {MAX_PAYLOAD} bytes")]
    Oversized(usize),
    #[error("unknown frame type {0}")]
    UnknownType(u8),
    #[error("expected a control frame")]
    NotControl,
    #[error("invalid control message: {0}")]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl Frame {
    pub fn control(channel: u32, message: &Control) -> Self {
        // Cannot fail: control messages hold only strings, numbers and JSON values.
        let payload = Bytes::from(serde_json::to_vec(message).unwrap_or_default());
        Self {
            kind: FrameType::Control,
            channel,
            payload,
        }
    }

    pub fn terminal(channel: u32, payload: impl Into<Bytes>) -> Self {
        Self {
            kind: FrameType::Terminal,
            channel,
            payload: payload.into(),
        }
    }

    /// The bytes of the `ReadFile` request `id` (24.2).
    pub fn data(id: u32, payload: impl Into<Bytes>) -> Self {
        Self {
            kind: FrameType::Data,
            channel: id,
            payload: payload.into(),
        }
    }

    pub fn to_control(&self) -> Result<Control, FrameError> {
        match self.kind {
            FrameType::Control => Ok(serde_json::from_slice(&self.payload)?),
            FrameType::Terminal | FrameType::Data => Err(FrameError::NotControl),
        }
    }
}

/// Length-prefixed frame codec. Never panics on malformed input.
#[derive(Debug, Default, Clone, Copy)]
pub struct FrameCodec;

impl Decoder for FrameCodec {
    type Item = Frame;
    type Error = FrameError;

    fn decode(&mut self, src: &mut BytesMut) -> Result<Option<Frame>, FrameError> {
        let Some(mut header) = src.get(..HEADER_LEN) else {
            return Ok(None);
        };
        let kind = match header.get_u8() {
            0 => FrameType::Control,
            1 => FrameType::Terminal,
            2 => FrameType::Data,
            other => return Err(FrameError::UnknownType(other)),
        };
        let channel = header.get_u32();
        let len = header.get_u32() as usize;
        if len > MAX_PAYLOAD {
            return Err(FrameError::Oversized(len));
        }
        if src.len() < HEADER_LEN + len {
            return Ok(None);
        }
        src.advance(HEADER_LEN);
        let payload = src.split_to(len).freeze();
        Ok(Some(Frame {
            kind,
            channel,
            payload,
        }))
    }
}

impl Encoder<Frame> for FrameCodec {
    type Error = FrameError;

    fn encode(&mut self, frame: Frame, dst: &mut BytesMut) -> Result<(), FrameError> {
        let len = frame.payload.len();
        if len > MAX_PAYLOAD {
            return Err(FrameError::Oversized(len));
        }
        dst.put_u8(frame.kind as u8);
        dst.put_u32(frame.channel);
        dst.put_u32(len as u32);
        dst.extend_from_slice(&frame.payload);
        Ok(())
    }
}

/// Who opened the connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// The desktop app, through `hive bridge`. Its connection owns the service lifetime.
    App,
    /// `hive hook` (and `hive badge`, `hive statusline`): sends one event and disconnects; or
    /// `hive agents` (28.10): sends `list_agents` and reads the answer.
    Hook,
}

/// Control messages. Terminal-scoped messages use the frame channel as terminal id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Control {
    /// First message from every client. `keep_secs` and `app_id` (26.15) are optional, so
    /// protocol 1 stays compatible, and are left out when absent: the local app sends neither.
    /// `keep_secs`: how long the service keeps its terminals after this app connection ends
    /// without `Bye { end: true }` (absent: they end with it, #18). `app_id`: a random id per
    /// app launch, so a new connection of the same app takes over a stale one.
    Hello {
        protocol: u32,
        version: String,
        role: Role,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keep_secs: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        app_id: Option<String>,
    },
    /// App → service (26.15): the app is going. `end: true` ends every terminal at once, as
    /// #18; `end: false` keeps them for the connection's `keep_secs`, as a dropped link does.
    Bye {
        end: bool,
    },
    /// Handshake accepted. `distro` is the service's WSL distribution (`WSL_DISTRO_NAME`);
    /// optional, so adding it kept protocol 1 compatible. `warning` says why the service still
    /// uses the folders of Hive before 22.1 (its files could not be moved into `~/.hive`), for
    /// the status bar; optional too.
    Welcome {
        version: String,
        #[serde(default)]
        distro: Option<String>,
        #[serde(default)]
        warning: Option<String>,
        /// Who the service takes a teammate for (29.12): only on a connection through its
        /// shared socket, where the kernel named the peer ([`Guest`]); absent on the owner's
        /// own socket, and from an older service.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        you: Option<Guest>,
        /// Whether the service is shared now (29.12): its shared socket is open. Always true for
        /// a teammate's connection; left out when false, and absent from an older service.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        shared: bool,
    },
    /// Handshake refused; the connection is closed after this message. `terminals` (26.17):
    /// how many terminals the service runs, which restarting it would end; optional, so
    /// protocol 1 stays compatible, and left out when absent.
    VersionMismatch {
        protocol: u32,
        version: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        terminals: Option<u32>,
    },
    OpenTerminal {
        cwd: String,
        cols: u16,
        rows: u16,
        /// The Claude account the terminal gets (12.2): one of the settings' accounts, e.g. a
        /// session's own to resume it; `None`: the current account.
        #[serde(default)]
        account: Option<AccountDir>,
    },
    /// The terminal is running. `worktree` is the id of the followed worktree holding its
    /// `cwd` (`projects::place`: resolved, the deepest wins), `None` outside every followed
    /// project: the app shows the tab under that worktree. `account` is the name of the
    /// Claude account it runs as (21.7), shown when there is more than one.
    TerminalOpened {
        worktree: Option<String>,
        #[serde(default)]
        account: String,
    },
    Resize {
        cols: u16,
        rows: u16,
    },
    CloseTerminal,
    /// App → service, on an open terminal's channel (36.20): its tab closed, with Undo offered.
    /// It leaves every list and its agents' alerts, but its processes run on for some seconds,
    /// its output still going to this connection, which acknowledges it; then they end as with
    /// `CloseTerminal`. Answered with `TerminalHeld`. `AttachTerminal` meanwhile takes it back.
    HoldTerminal,
    /// App → service (9.19): `bytes` more of the terminal's output were written to its screen.
    /// The service stops reading a terminal's PTY while too much of it is unacknowledged.
    Ack {
        bytes: u32,
    },
    TerminalExited {
        code: Option<i32>,
    },
    /// Service → app, on the terminal's channel (36.20): `held` once its `HoldTerminal` is
    /// done, false when it can no longer be taken back (its time is over, too many are held,
    /// its worktree is going, or it could not be held): its `TerminalExited` follows.
    TerminalHeld {
        held: bool,
    },
    /// Service → app, on channel 0 right after an app connection is accepted (26.16): the
    /// terminals a dropped or replaced connection left running (26.15), each with its place
    /// and how many bytes of output it wrote so far. Sent only when there is one. The app
    /// answers each with `AttachTerminal`; until then its output only fills its ring.
    TerminalsKept {
        terminals: Vec<KeptTerminal>,
    },
    /// App → service, on a kept terminal's channel (26.16): its output goes to this connection
    /// from now on, after what it wrote from offset `from` on (what the app's screen already
    /// holds; 0 for a terminal the app does not know). When the ring no longer holds `from`,
    /// `TerminalReset` comes first, then the whole ring. Refused with `error` for a terminal
    /// that is not open or not kept. On a terminal this connection holds (`HoldTerminal`,
    /// 36.20) it undoes the close; nothing is replayed, since its output never stopped.
    AttachTerminal {
        from: u64,
    },
    /// Service → app, on the terminal's channel (26.16): the output after the `from` of its
    /// `AttachTerminal` is no longer all held, so its screen is cleared; the output that
    /// follows starts at `offset`, the oldest byte the ring still holds. Also to a watcher left
    /// behind (29.14a): the output that follows starts at `offset`, the last window the ring
    /// holds.
    TerminalReset {
        offset: u64,
    },
    /// Service → app, on channel 0 (29.14a): every terminal of a shared service, at `welcome`
    /// and when one opens, ends or is resized; a teammate's only of the shared spaces.
    Terminals {
        terminals: Vec<multiplayer::SharedTerminal>,
    },
    /// App → service, on a channel the app picks for it (29.14a): watch the terminal `terminal`
    /// (a `terminals` id) read-only, from offset `from` (0: what the ring holds). Answered by
    /// `terminal_opened` on that channel, then its output there; refused with `error` for a
    /// terminal that is not open, not shared, or the app's own.
    WatchTerminal {
        terminal: u32,
        from: u64,
    },
    /// App → service, on a watched terminal's channel (29.14a): stop watching it.
    UnwatchTerminal,
    /// App → service, on the channel of a terminal its app drives (29.14b): the teammate `to`
    /// (a login, a Collaborator watching it) drives it from now on; `app` names which of their
    /// apps when they have two. Refused with `error` otherwise.
    HandOver {
        to: String,
        app: Option<String>,
    },
    /// App → service, on a terminal's channel (29.14b): its opener or the owner drives it from
    /// now on; from its driver, it goes back to its opener.
    TakeBack,
    /// App → service, on a watched terminal's channel (29.14b, a Collaborator's): asks its
    /// driver to hand it over, as `drive_asked`.
    AskToDrive,
    /// App → service, on a terminal's channel (36.19): which of `texts`, words of a line it
    /// printed (untrusted; at most [`PATHS_LIMIT`], the rest not read), each a path with an
    /// optional `:line` or `:line:col`, name a file of its worktree. Answered by
    /// `terminal_paths` with the same `query`.
    FindPaths {
        query: u64,
        texts: Vec<String>,
    },
    /// Service → app, on the terminal's channel (36.19): the answer to `find_paths` `query`:
    /// the terminal's worktree (`None` outside every one) and the file each text names, in their
    /// order; `None` for anything but a regular file inside it, whatever is or is not there.
    TerminalPaths {
        query: u64,
        worktree: Option<String>,
        paths: Vec<Option<TerminalPath>>,
    },
    /// Service → app, on a terminal's channel (29.14b): the shared terminal it is (`terminal`,
    /// the service's id), who drives it now (a login and the display name), whether it is this
    /// app, and the PTY's size (the driver's); at a watch, an attach, a resync and each change.
    Driving {
        terminal: u32,
        driver: String,
        driver_name: String,
        you: bool,
        cols: u16,
        rows: u16,
    },
    /// Service → the driving app, on that terminal's channel (29.14b): the teammate `by` (a
    /// login; `by_name`, their display name; `app`, the app asking) asks to drive the terminal
    /// `terminal`.
    DriveAsked {
        terminal: u32,
        by: String,
        by_name: String,
        app: Option<String>,
    },
    /// Raw hook payload from `hive hook`, tagged with the terminal it came from. `sent_ns` is
    /// `CLOCK_MONOTONIC` (shared by every process on the machine) when `hive hook` started:
    /// the service applies an agent's states in this order, not in arrival order.
    Hook {
        event: String,
        terminal_id: Option<String>,
        payload: serde_json::Value,
        sent_ns: u64,
    },
    /// `hive badge` → service (on a hook connection) → app: a short label for the terminal on
    /// the frame channel (its `HIVE_TERMINAL_ID`); empty clears it. The service drops control
    /// characters, trims and cuts it at 40 characters, and forwards it only while that
    /// terminal is open.
    Badge {
        text: String,
    },
    /// `hive edit` → service (38.11, on a hook connection), channel n (its `HIVE_TERMINAL_ID`):
    /// show Claude's prompt file `path` (absolute) in the app of the owner's driving terminal n.
    /// Answered by `PromptShown`, then, once the user is done, `PromptClosed`, the connection
    /// staying open meanwhile; or by `Error`: Hive does not show it.
    EditPrompt {
        path: String,
    },
    /// Service → `hive edit` (38.11): an app shows the prompt; wait for `PromptClosed`.
    PromptShown,
    /// Service → app, channel n (38.11), the owner's only: Claude in terminal n waits for the
    /// prompt `prompt`, `content` now, to be edited. Sent again to an app that attaches the
    /// terminal, and to a reloaded page.
    PromptOpened {
        prompt: String,
        content: String,
    },
    /// App → service (38.11): the prompt's text as typed so far, saved in Claude's file. Answered
    /// only by `PromptFailed` or `PromptEnded`.
    SetPrompt {
        prompt: String,
        content: String,
    },
    /// App → service (38.11): the user is done. `content` is what Claude gets back; `None` gives
    /// the changes up (the text it came with). Answered by `PromptClosed`, `PromptFailed` or
    /// `PromptEnded`.
    ClosePrompt {
        prompt: String,
        content: Option<String>,
    },
    /// Service → app and `hive edit` (38.11): the prompt is saved, and Claude goes on with it.
    PromptClosed {
        prompt: String,
    },
    /// Service → app (38.11): nothing waits for the prompt any more (Claude or its terminal ended,
    /// or `hive edit` was stopped): what is typed from now on goes nowhere.
    PromptEnded {
        prompt: String,
    },
    /// Service → app (38.11): the prompt's text was not saved, and why (shown as is). It is still
    /// open.
    PromptFailed {
        prompt: String,
        message: String,
    },
    /// `hive statusline` → service (on a hook connection, 12.1): the 5-hour window Claude
    /// Code's statusline input shows for the Claude config folder `claude_dir`
    /// (`$CLAUDE_CONFIG_DIR`, else `$HOME/.claude`), and its 7-day window (15.3; absent from an
    /// older `hive statusline`), each when it shows one (28.1). `session` is what the input says
    /// of its own session (36.17), when it names one. At least one of the three.
    StatuslineUsage {
        claude_dir: String,
        #[serde(default)]
        usage: Option<SessionWindow>,
        #[serde(default)]
        week: Option<SessionWindow>,
        #[serde(default)]
        session: Option<StatuslineSession>,
    },
    /// The current account's 5-hour window (12.1) and its 7-day window (15.3; absent from an
    /// older service), each `None` when none came yet or it is past its own reset; either may
    /// come alone (28.1). Sent when either changes, and after the app's `Welcome`
    /// when there is one. `limit_at` and `week_limit_at` (17.23; absent from an older service)
    /// are when each window reaches 100% at its pace so far (Unix seconds, whole minutes),
    /// `None` when it would not before its reset.
    SessionUsage {
        usage: Option<SessionWindow>,
        #[serde(default)]
        week: Option<SessionWindow>,
        #[serde(default)]
        limit_at: Option<u64>,
        #[serde(default)]
        week_limit_at: Option<u64>,
    },
    /// The current account's `window` reached `threshold` percent (80 or 95, 17.23): sent once
    /// per threshold and window (a jump past both sends 95 alone). The app adds it to the inbox
    /// and shows an OS notification.
    UsageAlert {
        window: UsageWindow,
        threshold: u8,
        resets_at: u64,
    },
    /// A `claude` runs in this terminal without Hive's hooks: its state is not observed.
    UnhookedAgent,
    /// Service → app (17.25): the progress a program in this terminal reports with OSC 9;4
    /// (ConEmu's, which Claude Code emits), sent when it changes; `value` 0 to 100.
    TerminalProgress {
        state: ProgressState,
        value: u8,
    },
    /// Service → app (17.25): a command the shell marked with OSC 133 (`C` … `D;<exit>`) ran
    /// for at least the `notifications.command_secs` setting and ended in a terminal with no
    /// agent, out of view of the focused window: an inbox item and an OS notification.
    /// `exit` is the status the shell reported, `None` when it gave none.
    CommandFinished {
        exit: Option<i32>,
        secs: u64,
        /// Its space is silenced for this app (36.15): the inbox item alone. Omitted when it is
        /// not.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        quiet: bool,
    },
    /// Service → app (17.25): a program in this terminal, which has no agent, asked for a
    /// notification (OSC 9 `<body>` or OSC 777 `notify;<title>;<body>`), its text cleaned
    /// and cut: an inbox item, and an OS notification when `notify` (the terminal is not in
    /// view of the focused window).
    TerminalNotification {
        title: String,
        body: String,
        notify: bool,
        /// Its space is silenced for this app (36.15): the inbox item alone. Omitted when it is
        /// not.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        quiet: bool,
    },
    /// An agent started in this terminal (the frame channel is its `HIVE_TERMINAL_ID`). It is
    /// placed by its own `cwd`, not the terminal's (#19): `project` and `worktree` are the ids
    /// of the followed worktree containing `cwd`, or `None` outside every followed project.
    AgentDetected {
        /// The agent's session id.
        id: String,
        project: Option<String>,
        worktree: Option<String>,
        cwd: Option<String>,
    },
    /// The agent's displayed state (after "the most urgent wins") and its live subagents.
    /// `urgency` and `pending` are `state`'s (`AgentState::urgency`/`pending`), so the app
    /// can roll agents up and count them without its own table; except that an agent that
    /// finished while its terminal was in view (see `View`) is not pending.
    /// Sent on the agent's terminal channel whenever it changes, and for every live agent
    /// right after the app's `Welcome`.
    AgentState {
        id: String,
        state: AgentState,
        urgency: u8,
        pending: bool,
        /// It waits for you because the user interrupted it (Esc/Ctrl+C, or declined a
        /// dialog): not pending, and nothing alerts (no tone, inbox or OS notification).
        interrupted: bool,
        /// Set only on the message whose displayed `state` changed (hive.md item 5, 2.4): see
        /// [`Alert`]. `None` for an agent's first state and the snapshot after `Welcome`.
        alert: Option<Alert>,
        /// Show an OS notification for this `alert` (hive.md item 5, 13.4): it has one and the
        /// agent's terminal is not the one in view of the focused window (see `View`).
        notify: bool,
        subagents: Vec<SubagentState>,
        /// What the agent itself is doing (its current tool call), cleared when its turn ends.
        activity: Option<String>,
        /// What the dialog shown asks (36.10): the first line of the permission's command, of the
        /// question or of the plan. Untrusted text, cleaned and cut by the adapter; a command may
        /// hold a secret, so this field is for the agent's recipients only, and is put in no log,
        /// OS notification, `hive agents` or plugin. `activity` has its own rule: for a Bash call
        /// with no description it is the command's first line, wherever `activity` is shown.
        /// Omitted without one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        asks: Option<String>,
        /// Wall clock (ms since the Unix epoch) when the dialog that `asks` opened: later than
        /// `since_ms` when another one came first. Omitted without `asks`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        asks_since_ms: Option<u64>,
        /// Wall clock (ms since the Unix epoch) when the displayed `state` began.
        since_ms: u64,
        /// Its background commands (28.8): the running ones, oldest first, and those that
        /// ended in the last 10 s; omitted when there are none.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        background: Vec<BackgroundCommand>,
        /// This app's person keeps it pending (36.9, `MarkAgent`): `pending` for them, looked at
        /// or not, until its `state` changes. Omitted when they do not.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        kept: bool,
        /// This app's person asked to be reminded of it (36.9, `MarkAgent`) at this wall clock
        /// (ms since the Unix epoch): not `pending` for them until then. Omitted without one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remind_at: Option<u64>,
        /// Its space is silenced for this app (36.15, `SilenceSpace`) and this state's alert is
        /// held back, or an earlier one of its burst alerted this app already (36.11, `stop`): an
        /// `alert` is the inbox item alone, with no tone, Dock bounce or OS notification
        /// (`notify` is false). Omitted when it is not.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        quiet: bool,
        /// Why its turn failed, when the cause is one that stops many agents at once (36.11), for
        /// its recipients only: the agents of one `group` are one row of the bell. Omitted with
        /// any other state or failure, and when its alert was held back in a silenced space.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stop: Option<Stop>,
        /// The agent's own last turn failed, whatever the cause, and nothing happened since: its
        /// `state` is that error, or waiting for you once Claude Code told of it idle (36.13).
        /// Omitted when it is not.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        failed: bool,
        /// The agent itself looks stuck (37.6): a quiet sign that only informs, so it changes no
        /// `pending` and no `alert`. Omitted when it does not.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stuck: Option<Stuck>,
    },
    /// Service → app (28.8): one of the agent's background commands (`agent`, its session
    /// id; `id`, the task id) ended, once per command: an inbox item. `alert` is the service's
    /// call: `failed` (status `failed`, or an exit code other than 0) also plays the tone and,
    /// when `notify` (the agent is not in view of the focused window), an OS notification;
    /// `quiet` is the inbox item alone. Sent on the agent's terminal channel.
    BackgroundFinished {
        agent: String,
        id: String,
        kind: BackgroundKind,
        command: String,
        description: Option<String>,
        /// The subagent that started it, when known.
        by: Option<String>,
        status: BackgroundStatus,
        exit: Option<i32>,
        /// How long it ran, as the service saw it.
        secs: u64,
        alert: BackgroundAlert,
        notify: bool,
        /// Its space is silenced for this app (36.15): the inbox item alone, a failure's too.
        /// Omitted when it is not.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        quiet: bool,
    },
    /// Service → app (37.9): the agent `id` met one of the user's own alert rules
    /// (`agents.alert_rules`), named `rule`: a bell row, with the tone when `tone` and an OS
    /// notification when `notify`, as the rule asks, less what a silenced space, the agent in view
    /// or too many at once hold back. Never what matched. To the owner's apps only, on the agent's
    /// terminal channel.
    RuleAlert {
        id: String,
        rule: String,
        tone: bool,
        notify: bool,
    },
    /// The worktrees a live subagent works in as its own (#22) and no agent runs in: the
    /// sidebar shows each only under its subagent, not in its project's list. Sent when the
    /// set changes, and after the app's `Welcome` when it is not empty.
    SubagentWorktrees {
        worktrees: Vec<String>,
    },
    /// The agent's session name from its log (the user's, else Claude's), sent when it is
    /// first known and whenever it changes.
    AgentTitle {
        id: String,
        title: String,
    },
    /// The agent's tokens from its transcript, sent when they change (read at most once a
    /// second, after `Stop`, `SubagentStop` and `PostToolUse`) and for every agent with a usage
    /// right after the app's `Welcome`. `context_tokens` is the last turn's input with cache
    /// writes and reads; `context_limit` the model's window: 1M for a `[1m]` variant of the
    /// transcript's model and the models known to be 1M, else 200k; at least 1M once the
    /// context passed 200k; a hook that gives the model's exact window replaces all of that
    /// (36.18). `output_tokens` the session's output so far. `model` (its id, cleaned, at most 128
    /// bytes) and `effort` are what the agent runs with, from its hooks, the model else from its
    /// transcript; left out when not known.
    AgentUsage {
        id: String,
        context_tokens: u64,
        context_limit: u64,
        output_tokens: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effort: Option<Effort>,
    },
    /// The agent's prompt cache (36.17), from its statusline, on its terminal's channel: sent
    /// when it changes and, when there is one, right after the app's `Welcome`. `None` once its
    /// Claude Code says nothing of it anymore.
    AgentCache {
        id: String,
        cache: Option<PromptCache>,
    },
    /// The agent's session ended, or its terminal exited.
    AgentRemoved {
        id: String,
    },
    /// `hive agents` → service (28.10), on a hook-role connection: every live agent, answered
    /// by one `agent_listed` per agent, in terminal order, then `agents_listed`. Read only.
    ListAgents,
    /// Service → `hive agents`: one live agent (see [`ListedAgent`]).
    AgentListed {
        agent: ListedAgent,
    },
    /// Service → `hive agents`: the list is complete; the service closes the connection.
    AgentsListed,
    /// App → service: every project with its worktrees, answered by `Projects`. Sent after
    /// the handshake and on an explicit refresh.
    ListProjects,
    Projects {
        projects: Vec<Project>,
    },
    /// App → service: follow the git repository containing `path` (#4). Answered by
    /// `ProjectAdded` (also when it is already followed) or `AddProjectFailed`.
    AddProject {
        path: String,
    },
    ProjectAdded {
        project: Project,
    },
    AddProjectFailed {
        path: String,
        error: ProjectError,
        /// Readable explanation, shown as is.
        message: String,
    },
    /// App → service: create the folder `name` (one path segment, `CreateDir`'s rules) in the
    /// folder `parent` (a Linux path, `Dirs`' `linux_path`), run `git init` in it when `git`,
    /// and follow it in the current space as `AddProject` does (23.2). Never over an existing
    /// entry. Answered by `ProjectCreated` (after `Spaces`) or `AddProjectFailed`.
    CreateProject {
        parent: String,
        name: String,
        git: bool,
    },
    /// The folder `path` was created and `project` follows it (the project holding it).
    ProjectCreated {
        project: Project,
        path: String,
    },
    /// App → service: create the folder `name` in the folder `parent` (a Linux path, `Dirs`'
    /// `linux_path`), for a folder field (23.2). `name` is one path segment: not empty, none of
    /// `/ \ : * ? " < > |`, no leading `.`, no control character. Never over an existing entry. Answered
    /// by `DirCreated` or `CreateDirFailed`.
    CreateDir {
        parent: String,
        name: String,
    },
    /// The folder `name` was created in `parent` (as the request had them).
    DirCreated {
        parent: String,
        name: String,
    },
    CreateDirFailed {
        parent: String,
        name: String,
        /// Shown as is.
        message: String,
    },
    /// App → service: `git init` in the folder project `id` (23.1). Nothing answers it: once
    /// the folder is a repository, the watch of git's registry sends `Projects`, with `id`
    /// a project; a failure is an `Error`.
    InitGit {
        id: String,
    },
    /// App → service: stop following the project `id` (9.28); its files stay on disk.
    /// Answered by `Spaces`, `Settings` (when it had settings), then `ProjectRemoved`, or by
    /// `RemoveProjectFailed`.
    RemoveProject {
        id: String,
    },
    ProjectRemoved {
        id: String,
    },
    /// Nothing changed. Shown as is.
    RemoveProjectFailed {
        id: String,
        message: String,
    },
    /// Every space (6.14) and the current one, whose projects the sidebar and the Sessions
    /// panel show. Sent before `projects` in answer to `ListProjects`, before `ProjectAdded`,
    /// and in answer to every space request.
    Spaces {
        spaces: Vec<Space>,
        current: String,
    },
    /// App → service: a new, empty space, which becomes the current one.
    CreateSpace {
        name: String,
        env: SpaceEnv,
    },
    /// App → service: renames a space and replaces its terminals' environment (new
    /// terminals only).
    UpdateSpace {
        id: String,
        name: String,
        env: SpaceEnv,
    },
    /// App → service: removes a space without projects (never the last one).
    DeleteSpace {
        id: String,
    },
    /// App → service: makes `id` the current space.
    SelectSpace {
        id: String,
    },
    /// App → service (36.15): silences the space `id` for the service's owner, or (`silence`
    /// none) lets it alert again. The owner's alone, and theirs only: a teammate is alerted as
    /// before. Answered by `Silences` (to each of their apps when that changed something), or by
    /// `SpaceFailed`.
    SilenceSpace {
        id: String,
        silence: Option<Silence>,
    },
    /// Service → app (36.15): the owner's silenced spaces, by id, all of them. Sent after
    /// `Spaces` in answer to `ListProjects` when there are some, and whenever they change (one
    /// that ended too). Never to a teammate.
    Silences {
        spaces: BTreeMap<String, Silence>,
    },
    /// A space request refused, with nothing changed. Shown as is.
    SpaceFailed {
        message: String,
    },
    /// App → service: the accounts logged in to `gh` (9.30), in `gh_config_dir` when set
    /// (the space dialog's GitHub CLI config folder). Answered by `GhAccounts`.
    ListGhAccounts {
        gh_config_dir: Option<String>,
    },
    /// App → service: makes `account` the active one of `gh` itself (`gh auth switch`), for
    /// every shell on the machine; the app asks the human first. Answered by `GhAccounts`.
    SwitchGhAccount {
        gh_config_dir: Option<String>,
        account: GhAccount,
    },
    /// The accounts of `gh` in `gh_config_dir` (as asked), logins only: never a token.
    /// `problem` says why the list is empty or incomplete (no `gh`, not logged in, a failed
    /// switch), shown as is.
    GhAccounts {
        gh_config_dir: Option<String>,
        accounts: Vec<GhLogin>,
        problem: Option<String>,
    },
    /// App → service: the git identity of `account` (21.5), as `gh api user` run with its
    /// token (looked up in `gh_config_dir` when set) gives it. Answered by `GhIdentity` or
    /// `GhIdentityFailed`.
    GetGhIdentity {
        gh_config_dir: Option<String>,
        account: GhAccount,
    },
    /// `account`'s git name (its login) and email (`<id>+<login>@users.noreply.<host>`).
    GhIdentity {
        account: GhAccount,
        name: String,
        email: String,
    },
    /// Why `account`'s identity is not known (no `gh`, no token, GitHub's error), shown as is.
    GhIdentityFailed {
        account: GhAccount,
        message: String,
    },
    /// App → service: whether each Claude account (12.2), the default one first, has logged
    /// in (21.6); answered by `ClaudeLogins`.
    ListClaudeLogins,
    /// Whether each Claude account has logged in: its `.claude.json` has an `oauthAccount`
    /// (never the credentials, #45). The default account first, then the settings' accounts.
    /// A remote host's (27.11) is that host's own: the status bar of its spaces shows it.
    ClaudeLogins {
        logins: Vec<ClaudeLogin>,
        /// Whether the service finds a `claude` on the user's `PATH` (the one its wrapper
        /// runs); Hive never installs one (#52).
        #[serde(default)]
        claude: bool,
    },
    /// Something the human should know that has no place of its own, shown as is in a toast
    /// that stays until dismissed: e.g. a terminal that could not get its space's GitHub
    /// account (9.30).
    Notice {
        message: String,
    },
    /// App → service: the pull requests of a followed project's GitHub repository (9.31),
    /// answered by `Pulls`. Without `force`, a list fetched less than 2 minutes ago is sent
    /// again instead of asking GitHub.
    ListPulls {
        project: String,
        force: bool,
    },
    /// The pull requests the project's space account opened and those asking for its review,
    /// the most recently updated first; `error` says why none could be listed (no GitHub
    /// remote, `gh`'s message, GitHub's rate limit and when Hive asks again).
    Pulls {
        project: String,
        repo: Option<PullRepo>,
        mine: Vec<PullSummary>,
        review: Vec<PullSummary>,
        /// When GitHub was asked (ms since the epoch); 0 when it was not.
        fetched_ms: u64,
        error: Option<String>,
        /// Nothing failed: no remote of the repository is on the space's GitHub host, a lasting
        /// fact the app shows quietly (36.5). `error` says it in words.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        no_remote: bool,
    },
    /// App → service: one pull request's details, answered by `Pull`.
    OpenPull {
        project: String,
        number: u64,
    },
    Pull {
        project: String,
        number: u64,
        pull: Option<PullDetail>,
        error: Option<String>,
    },
    /// Service → app, after the `Pull` `OpenPull` is answered with (38.10): its review threads,
    /// the open ones first, then the outdated and the resolved, each oldest first; `more` that
    /// GitHub has are not here. None with an `error`.
    PullThreads {
        project: String,
        number: u64,
        threads: Vec<PullThread>,
        more: u64,
        error: Option<String>,
    },
    /// App → service, channel n (38.10): the text to paste into terminal n, an agent's, for
    /// `quote`, someone else's words the user picked. Answered by `Quoted` with `id`. Nothing is
    /// sent to the agent: the app pastes it, and the user presses Enter (#52).
    QuoteForAgent {
        id: u64,
        quote: Quote,
    },
    /// The answer to `quote_for_agent` `id`, on channel 0: `quote` as marked text, bounded, with
    /// nothing in it a terminal or Claude Code acts on (`hive::quote`). Empty with an `error`: why
    /// it is not to be pasted there (no `claude` runs in the terminal: a shell would run it).
    Quoted {
        id: u64,
        paste: String,
        error: Option<String>,
    },
    /// App → service (38.14): the text `quote_for_agent` would give for `quote`, only to be shown
    /// to the user before it is sent. It names no terminal, so its answer, `QuoteShown` with `id`,
    /// is another message: nothing pastes it.
    ShowQuote {
        id: u64,
        quote: Quote,
    },
    /// The answer to `show_quote` `id`, on channel 0.
    QuoteShown {
        id: u64,
        text: String,
    },
    /// App → service: acts on a pull request (the app asks before merging or closing).
    /// Answered by `PullDone` (then the pull request and the list again) or `PullFailed`; a
    /// checkout by `WorktreeCreated`.
    ActOnPull {
        project: String,
        number: u64,
        action: PullAction,
    },
    /// App → service: opens a pull request from the branch of the worktree `worktree` into
    /// `base`. Answered by `PullDone` (then the list again) or `PullFailed` with no number.
    CreatePull {
        worktree: String,
        title: String,
        body: String,
        base: String,
        draft: bool,
        /// Push the branch first, as `Push` does (27.6), to this remote and ref (`PushTarget`'s,
        /// as the user confirmed them) when it is not on GitHub yet.
        #[serde(default)]
        push: Option<PushAt>,
    },
    /// An action on a pull request worked; `message` is shown as is.
    PullDone {
        project: String,
        number: u64,
        message: String,
    },
    /// An action on a pull request (`number`), or creating one (none), failed: `gh`'s message.
    PullFailed {
        project: String,
        number: Option<u64>,
        message: String,
    },
    /// The pull request `number` of the project's worktree `worktree` (its id) merged or
    /// closed (`state`), as a `Pulls` list showed (17.27): the app offers to remove the
    /// worktree. Sent once per pull request (again only after it was reopened), never with
    /// another open one on the worktree's branch, never for the main worktree.
    PullEnded {
        project: String,
        worktree: String,
        number: u64,
        title: String,
        state: PullState,
    },
    /// App → service: the latest workflow runs of a followed project's GitHub repository
    /// (9.32), on `branch` only when given; answered by `Runs`. Fetched from GitHub as
    /// `ListPulls` is: at most once per 2 minutes for a project, branch and account unless
    /// `force`d.
    ListRuns {
        project: String,
        branch: Option<String>,
        force: bool,
    },
    /// The runs, the newest first; `error` says why none could be listed.
    Runs {
        project: String,
        branch: Option<String>,
        runs: Vec<RunSummary>,
        /// When GitHub was asked (ms since the epoch); 0 when it was not.
        fetched_ms: u64,
        error: Option<String>,
        /// Nothing failed: no remote of the repository is on the space's GitHub host, a lasting
        /// fact the app shows quietly (36.5). `error` says it in words.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        no_remote: bool,
    },
    /// App → service: one run's jobs and steps, answered by `Run`.
    OpenRun {
        project: String,
        run: u64,
    },
    Run {
        project: String,
        run: u64,
        detail: Option<RunDetail>,
        error: Option<String>,
    },
    /// App → service: the tail of job `job`'s log, answered by `JobLog`.
    OpenJobLog {
        project: String,
        job: u64,
    },
    JobLog {
        project: String,
        job: u64,
        log: Option<String>,
        error: Option<String>,
    },
    /// App → service: re-runs or cancels run `run` (the app asks before cancelling).
    /// Answered by `RunDone`, then `Run` and the `branch` list (as in `ListRuns`) again, or
    /// by `RunFailed`.
    ActOnRun {
        project: String,
        run: u64,
        action: RunAction,
        branch: Option<String>,
    },
    /// An action on a run worked; `message` is shown as is.
    RunDone {
        project: String,
        run: u64,
        message: String,
    },
    /// An action on a run failed: `gh`'s message.
    RunFailed {
        project: String,
        run: u64,
        message: String,
    },
    /// App → service (27.6): the files `paths` of the worktree `worktree` staged (`git add`)
    /// or unstaged (`git restore --staged`), a rename's old path with it. Answered by
    /// `GitDone` or `GitFailed`; the files watch sends the changes.
    StageFiles {
        worktree: String,
        paths: Vec<String>,
        staged: bool,
    },
    /// App → service (37.15): the changes of the file `path` of `worktree` that can be staged
    /// or unstaged one by one, against `HEAD`. Answered by `FileHunks`. The owner's alone.
    ListHunks {
        worktree: String,
        path: String,
    },
    /// App → service (37.15): stages, unstages or discards one hunk of the last `FileHunks`;
    /// refused when the file, the index or `HEAD` moved since, and a discard as a `Restore` is
    /// too. Answered by `FileHunks`, as they are then. The owner's alone.
    ApplyHunk {
        worktree: String,
        path: String,
        ask: HunkAsk,
    },
    /// The hunks of a file (37.15), in the order of their lines on disk.
    FileHunks {
        worktree: String,
        path: String,
        /// `File`'s token of the bytes on disk they were made from; `None` when it is gone.
        version: Option<String>,
        /// An opaque token of the index, `HEAD` and what `git add` would store they were made
        /// from.
        index: String,
        hunks: Vec<Hunk>,
        /// Why there are none, or what they leave out: only the whole file can be staged for it.
        note: Option<String>,
        /// Why the `ApplyHunk` this answers did nothing.
        failed: Option<String>,
        /// A discard changed the file, though it may have stopped (`failed`): what puts it back
        /// (`UndoRestore`).
        save: Option<u64>,
    },
    /// App → service: commits what is staged in `worktree` with `message` (`git commit`, the
    /// space's git identity, the repository's hooks). Answered by `GitDone` or `GitFailed`.
    Commit {
        worktree: String,
        message: String,
    },
    /// App → service: where `Push` would push the branch of `worktree`; answered by
    /// `PushTarget`.
    GetPushTarget {
        worktree: String,
    },
    /// Where the branch of `worktree` goes on a push: its upstream (`remote/branch`), or with
    /// none `origin/<branch>`, set as its upstream (`set_upstream`). `error`: why it cannot
    /// be pushed (no branch, no `origin`).
    PushTarget {
        worktree: String,
        branch: Option<String>,
        /// e.g. `origin/main`, to show.
        target: Option<String>,
        /// The remote and its ref, exactly, for `Push` to confirm.
        at: Option<PushAt>,
        set_upstream: bool,
        /// Its commits the remote-tracking branch has not (none known without it).
        ahead: Option<u64>,
        error: Option<String>,
    },
    /// App → service: pushes the branch of `worktree` to `PushTarget`'s target, never forced;
    /// `branch` and `at` are what the user confirmed: refused when either changed since.
    /// Answered by `GitDone` or `GitFailed` (git's message, e.g. a rejected push).
    Push {
        worktree: String,
        branch: String,
        at: PushAt,
    },
    /// A git action of the Changes panel worked; `message` is shown as is.
    GitDone {
        worktree: String,
        action: GitAction,
        message: String,
    },
    /// A git action failed: git's own message, or why it was refused.
    GitFailed {
        worktree: String,
        action: GitAction,
        message: String,
    },
    /// App → service: the workflows of a followed project that can be run by hand
    /// (`workflow_dispatch`), as the worktree `worktree`'s `HEAD` has them. Answered by
    /// `Workflows`.
    ListWorkflows {
        project: String,
        worktree: String,
    },
    Workflows {
        project: String,
        worktree: String,
        workflows: Vec<Workflow>,
        error: Option<String>,
    },
    /// App → service: runs the workflow `workflow` (its file name) on `branch` with `inputs`
    /// (`gh workflow run`). Answered by `WorkflowStarted`, then the run and the `branch` list
    /// as `ActOnRun`; or by `WorkflowFailed`.
    RunWorkflow {
        project: String,
        workflow: String,
        branch: String,
        inputs: Vec<WorkflowValue>,
    },
    /// The workflow was started; `run` is its new run once GitHub lists it.
    WorkflowStarted {
        project: String,
        branch: String,
        run: Option<u64>,
        message: String,
    },
    WorkflowFailed {
        project: String,
        message: String,
    },
    /// App → service: the local and remote branches of a followed project, answered by
    /// `Branches`.
    ListBranches {
        project: String,
    },
    Branches {
        project: String,
        /// Short names, e.g. `main`, sorted by git.
        local: Vec<String>,
        /// e.g. `origin/main`; remote `HEAD` symrefs are left out.
        remote: Vec<String>,
        /// The branch checked out in the main worktree: the base when none is given.
        current: Option<String>,
        /// Why the branches could not be listed.
        error: Option<String>,
    },
    /// App → service: checks a new worktree's name with the CLI's rule (#33), answered by
    /// `WorktreeNameValidated`. Sent as the user types.
    ValidateWorktreeName {
        project: String,
        name: String,
    },
    WorktreeNameValidated {
        project: String,
        name: String,
        /// Where the worktree would go, relative to the project, e.g. `.claude/worktrees/x/`.
        folder: String,
        /// The branch it would get, e.g. `worktree-x`.
        branch: String,
        /// Why the name is refused, worded as `hive worktree create` says it.
        error: Option<String>,
    },
    /// App → service: `hive worktree create` for a followed project. Answered by
    /// `WorktreeCreated` or `CreateWorktreeFailed`.
    CreateWorktree {
        project: String,
        name: String,
        /// Local or remote branch to start from; the main worktree's HEAD when `None`.
        base: Option<String>,
    },
    /// App → service: a new worktree for issue `number` of a followed project's GitHub
    /// repository (17.24), on a branch named from its number and title (`<number>-<title>`,
    /// sanitised), from `base` (as `CreateWorktree`). Answered by `WorktreeCreated` or
    /// `CreateWorktreeFailed` with the name `#<number>`.
    CreateIssueWorktree {
        project: String,
        number: u64,
        base: Option<String>,
    },
    WorktreeCreated {
        /// The project with its updated worktrees.
        project: Project,
        /// The new worktree's path (also its id).
        path: String,
        /// What the CLI prints on stderr, e.g. a competing `WorktreeCreate` hook.
        notes: Vec<String>,
    },
    CreateWorktreeFailed {
        project: String,
        name: String,
        message: String,
    },
    /// App → service: `git worktree remove` of a linked worktree of a followed project, with
    /// `--force` when `force`. Without it, a worktree with changes or a process working in it
    /// is kept. The branch stays. Answered by `WorktreeRemoved` or `RemoveWorktreeFailed`.
    RemoveWorktree {
        path: String,
        force: bool,
    },
    WorktreeRemoved {
        /// The project with its updated worktrees.
        project: Project,
        path: String,
    },
    RemoveWorktreeFailed {
        path: String,
        message: String,
    },
    /// App → service: renames a Claude worktree of a followed project (folder and, while it is
    /// still on it, its `worktree-<name>` branch), never while a process works in it.
    /// Answered by `WorktreeRenamed` or `RenameWorktreeFailed`.
    RenameWorktree {
        path: String,
        name: String,
    },
    WorktreeRenamed {
        /// The project with its updated worktrees.
        project: Project,
        /// The old path.
        from: String,
        /// The new path (also its id).
        path: String,
    },
    RenameWorktreeFailed {
        path: String,
        name: String,
        message: String,
    },
    /// App → service: "Review in a new worktree…" (27.4) of the worktree `path` of a followed
    /// project: a Claude worktree `review-<name>` on a new branch of the same name, from the tip
    /// of `path`'s branch, linked to `path` as its review (`Worktree::review_of`). Answered by
    /// `WorktreeCreated`, or `CreateWorktreeFailed` with `path` as its name.
    CreateReview {
        path: String,
    },
    /// App → service: what "Bring changes back" of the review worktree `path` would do,
    /// answered by `BringBackPlan`. Nothing changes.
    PlanBringBack {
        path: String,
    },
    BringBackPlan {
        path: String,
        /// `None` with `error` when nothing can be brought back.
        plan: Option<ReviewPlan>,
        error: Option<String>,
    },
    /// App → service, on the user's click only (#12): brings the review `path`'s commits into
    /// its reviewed worktree's branch, in that worktree: a fast-forward when possible, else a
    /// merge commit (never a rebase). Refused when either worktree has uncommitted changes, or
    /// when anything differs from the plan shown: the reviewed branch `into` at `base`, the
    /// review's branch at `tip`; a conflict is aborted and its message answered. Answered by
    /// `BroughtBack` or `BringBackFailed`.
    BringBack {
        path: String,
        into: String,
        base: String,
        tip: String,
    },
    BroughtBack {
        /// The project with its updated worktrees.
        project: Project,
        path: String,
        /// The commits brought, and whether it was a fast-forward.
        commits: u64,
        fast_forward: bool,
    },
    BringBackFailed {
        path: String,
        message: String,
    },
    /// App → service: "Discard review" of the review worktree `path`: removed as
    /// `RemoveWorktree` removes it (4.4's checks, `--force` when `force`); its `review-<name>`
    /// branch is deleted too when every commit of it is on the reviewed branch, else kept.
    /// Answered by `WorktreeRemoved` or `RemoveWorktreeFailed`.
    DiscardReview {
        path: String,
        force: bool,
    },
    /// App → service: watch this worktree of a followed project for the files panel,
    /// answered by `Files` now and after every change. Only one worktree is watched: this
    /// replaces the previous one. Its `Changes` are listed against `base`.
    WatchWorktree {
        path: String,
        base: DiffBase,
    },
    /// App → service: stop watching (the files panel closed).
    UnwatchWorktree,
    /// Service → app: a worktree's status changed since it was last sent (checked every 30 s,
    /// and after a change in the watched worktree); `None` when git could not tell.
    WorktreeStatus {
        path: String,
        status: Option<WorktreeStatus>,
    },
    /// Service → app: which worktrees of `project` would conflict if merged (37.11), replacing
    /// what was sent for it: when that changes, and after the app's `Welcome`. A worktree with
    /// nothing to say is left out; an empty list says nothing was found, never that every pair
    /// was compared. The owner's apps only.
    Conflicts {
        project: String,
        worktrees: Vec<WorktreeConflicts>,
    },
    /// App → service, sent when it changes: the terminal shown (none while a file, or
    /// nothing, is), whether the app window has the focus and whether it is visible at all. An
    /// agent waiting for you in that terminal while the window has the focus was seen, so it is
    /// not pending (15.6). The worktree health check pauses while it is hidden (D18.11).
    ///
    /// On a shared service it is also the source of `presence` (29.15): the worktree shown, its
    /// tab (a path the service checks: relative, no `..`, at most
    /// [`multiplayer::VIEW_PATH_LIMIT`] bytes) and the first line in view, and the person this
    /// app follows (kept by the service for 29.16's alerts, never sent to anyone).
    View {
        terminal: Option<u32>,
        focused: bool,
        visible: bool,
        #[serde(default)]
        worktree: Option<String>,
        #[serde(default)]
        tab: Option<multiplayer::ViewTab>,
        #[serde(default)]
        line: Option<u32>,
        #[serde(default)]
        following: Option<multiplayer::Following>,
    },
    /// Service → app on a shared service (29.15): where the other connected apps are, sent when
    /// it changes, at most 4 a second. A place outside the shared spaces is never named
    /// (worktree, tab and line null); a dropped app shows as `reconnecting` for 30 s.
    Presence {
        people: Vec<multiplayer::PresencePerson>,
    },
    /// Every file of the watched worktree `path` that git lists (tracked, and untracked but
    /// not ignored), as sorted `/`-separated relative paths.
    Files {
        path: String,
        files: Vec<String>,
        /// What git ignores, sorted, apart from `files`: files, and folders as `dir/` (shown
        /// closed), with one level of what each folder in `ExpandIgnored` holds.
        ignored: Vec<String>,
        /// The list stopped at the service's cap.
        truncated: bool,
    },
    /// App → service: the ignored folders open in the files tree of the watched worktree
    /// `path` (relative, no trailing `/`), replacing the last ones sent. While a folder is one
    /// that `Files` lists in `ignored`, what it holds is listed (one level) and watched; a
    /// closed folder costs nothing. Answered by `Files` when the list changes.
    ExpandIgnored {
        path: String,
        folders: Vec<String>,
    },
    /// App → service: what changed in a worktree of a followed project, answered by
    /// `Changes`.
    ListChanges {
        path: String,
        base: DiffBase,
    },
    /// App → service (27.1): mark the files `files` (paths of its `Changes`) of a worktree of a
    /// followed project as seen in its diff against `base`, or not (`seen` false). The marks are
    /// the asker's own (29.17): the person comes from its session. Answered by `Changes`, or
    /// `Error` when the marks cannot be kept.
    MarkSeen {
        path: String,
        base: DiffBase,
        files: Vec<String>,
        seen: bool,
        /// The `version` `File` told when the one file of `files` was shown (more are refused),
        /// empty when it was gone (37.12): one that changed since is not marked, and `Changes`
        /// names it (`not_marked`). `None`: the files are marked as they are on disk. Left out
        /// when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shown: Option<String>,
    },
    /// Every file that differs from the base (committed since it, staged, unstaged and
    /// untracked), sorted by path, with the line totals of all of them.
    Changes {
        /// The worktree, as asked.
        path: String,
        /// What the files are compared with: the base asked, or `head` when `base_error`
        /// says why not.
        base: DiffBase,
        /// The main worktree's branch this worktree can be compared with; `None` for the
        /// main worktree itself, or when that one is detached.
        branch: Option<String>,
        /// Why the base asked is not shown but `HEAD` is.
        base_error: Option<String>,
        files: Vec<ChangedFile>,
        added: u64,
        removed: u64,
        /// Why nothing could be listed, or why the list was cut short.
        error: Option<String>,
        /// The agents whose last turn can be compared with ([`DiffBase::Turn`]), the latest
        /// first.
        #[serde(default)]
        turns: Vec<TurnBase>,
        /// How many of `files` each other person saw against this base (29.17), the most first,
        /// at most [`multiplayer::SEEN_BY_MOST`]; `files[].seen` are the asker's own marks. Left
        /// out when empty.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        seen_by: Vec<multiplayer::SeenBy>,
        /// The file a `MarkSeen` with `shown` asked for and did not mark: it changed since it was
        /// shown (37.12). Left out otherwise.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        not_marked: Option<String>,
    },
    /// App → service: the commits of a worktree of a followed project to compare with (27.2),
    /// answered by `Commits`.
    ListCommits {
        path: String,
    },
    /// The last commits of the worktree `path`'s `HEAD` (at most 500), those of its branch
    /// first (`on_branch`), then the older ones, each newest first.
    Commits {
        path: String,
        commits: Vec<CommitInfo>,
        /// More commits were left out.
        truncated: bool,
        /// Why they could not be listed.
        error: Option<String>,
    },
    /// App → service (27.3): the review comments of a worktree of a followed project (or a
    /// folder project's folder), each moved to where its code is now. Answered by `Comments`.
    ListComments {
        path: String,
    },
    /// App → service (27.3): a comment `body` on the lines `from` to `to` (1-based, inclusive)
    /// of the file `file` of the worktree `path`, anchored on their text as it is on disk now.
    /// Answered by `Comments`, or `Error` when it is refused (a limit, a line past the file).
    AddComment {
        path: String,
        file: String,
        from: u32,
        to: u32,
        body: String,
    },
    /// App → service (27.3): resolves the comment `id` of the worktree `path`, or opens it
    /// again (`resolved` false). Answered by `Comments`.
    ResolveComment {
        path: String,
        id: u64,
        resolved: bool,
    },
    /// App → service (27.3): deletes the comment `id` of the worktree `path`: its author's own,
    /// or anyone's for the owner (29.17). Answered by `Comments`, or `Error` when it is refused.
    DeleteComment {
        path: String,
        id: u64,
    },
    /// App → service (29.17): the comment `id` of the worktree `path` now says `body`; its
    /// author's only. Answered by `Comments`, or `Error` when it is refused (not theirs, gone, a
    /// limit).
    EditComment {
        path: String,
        id: u64,
        body: String,
    },
    /// The mentions kept for this app's person (29.17), oldest first, at most
    /// [`multiplayer::MENTIONS_MOST`]: sent after `welcome` when there are some, and whenever
    /// theirs change (a comment naming them added, edited or deleted, one read).
    Mentions {
        items: Vec<multiplayer::Mention>,
    },
    /// App → service (29.17): this app's person has read their mention `id` (the inbox was
    /// opened). Answered by `Mentions` when it was unread.
    ReadMention {
        id: String,
    },
    /// App → service (29.16): what this app is alerted for on a shared service: `every` shared
    /// agent, or (false, the default) only the agents of the terminals its person drives and of
    /// the person it follows. Sent after every `welcome` and when the setting changes; any role.
    AlertFor {
        every: bool,
    },
    /// App → service (36.9): what this app's person asks of the agent `id`, which waits (or is
    /// idle, a resumed session): kept pending, reminded of later, or neither again. Theirs
    /// alone on a shared service; any role, for an agent they are sent. Answered by the agent's
    /// `agent_state` to each of their apps, or by an `error` when it cannot be done.
    MarkAgent {
        id: String,
        mark: AgentMark,
    },
    /// The review comments of the worktree `path` (27.3), oldest first, each where its code is
    /// now. Sent when asked, after a change to them, and after every refresh of the watched
    /// worktree while it has comments.
    Comments {
        path: String,
        comments: Vec<ReviewComment>,
    },
    /// App → service: the scripts of a worktree of a followed project (23.4), answered by
    /// `Scripts`.
    ListScripts {
        path: String,
    },
    /// The scripts the user can run in the worktree `path` (23.4): the project's run scripts
    /// from the settings first, then those read from the repository (`package.json`,
    /// `Taskfile.yml`, the Makefile) that no settings script of the same name replaces.
    /// Sent when asked, and for the watched worktree right after `WatchWorktree`, when its
    /// scripts change and when the settings change. Nothing runs until the user picks one.
    Scripts {
        path: String,
        scripts: Vec<Script>,
        /// Why a file was not read, or what was left out of it, one line each.
        problems: Vec<String>,
        /// The first port of the worktree's block of ten (`HIVE_PORT`, and `PORT` unless the
        /// service has its own); `None` when no block could be given.
        port: Option<u16>,
    },
    /// App → service: Claude Code's sessions of the followed projects, answered by `Sessions`.
    ListSessions,
    /// The most recent first, at most the service's cap (`truncated` when older ones were
    /// left out); `error` says why none could be read. Sent only when it differs from the
    /// last one the app got: when asked, and unasked when it changed once the app has one.
    Sessions {
        sessions: Vec<Session>,
        error: Option<String>,
        truncated: bool,
    },
    /// Sent once after `Welcome` when the app closed with sessions running in Hive's terminals:
    /// the app resumes each in a new terminal.
    RestoreSessions {
        sessions: Vec<OpenSession>,
    },
    /// App → service (37.10): the tokens Claude Code used in the followed projects, by day,
    /// project, worktree and model, as its session logs say. `days`: when each day begins where
    /// the user is (ms since the epoch, ascending, at most [`USAGE_DAYS`]), then when the last
    /// one ends. The current space's Claude account's, or every account's. Answered by
    /// `UsageHistory`, again while logs are still being counted. The owner's only.
    GetUsageHistory {
        days: Vec<u64>,
        all_accounts: bool,
    },
    /// The tokens of each of the `days` asked, and of each project over them, the most first.
    UsageHistory {
        days: Vec<UsageDay>,
        all_accounts: bool,
        /// The current space's account: the one counted, unless `all_accounts`.
        account: String,
        /// How many Claude accounts there are.
        accounts: u32,
        projects: Vec<UsageProject>,
        /// When what is known begins: what was used before is only what the logs still there at
        /// the first count said.
        since_ms: u64,
        /// Tokens used until then may not be counted (a bound reached, a log gone before it was
        /// read), when it is in the days asked: the numbers are partial.
        missing_ms: Option<u64>,
        /// The logs still being counted: another answer follows. `None`: every one is.
        counting: Option<UsageCounting>,
        /// Why some logs are not counted, or the count not kept: the numbers are partial, and
        /// each is tried again at the next count.
        error: Option<String>,
    },
    /// App → service: where Windows sees a listed session's log or working folder, to open or
    /// reveal it. Answered by `SessionLocated`.
    LocateSession {
        id: String,
        target: SessionTarget,
    },
    SessionLocated {
        id: String,
        target: SessionTarget,
        windows_path: Option<String>,
        error: Option<String>,
    },
    /// App → service: deletes a listed session's log (and its subagents' logs), never while it
    /// runs. Answered by `SessionDeleted` or `DeleteSessionFailed`.
    DeleteSession {
        id: String,
    },
    SessionDeleted {
        id: String,
    },
    DeleteSessionFailed {
        id: String,
        message: String,
    },
    /// App → service: moves a listed session's log (and its subagents' folder) into the Claude
    /// account `config_dir`'s folder (`None`: the default account), to resume it as that
    /// account (21.10, D22.5); never while it runs, never over a log already there. Its
    /// `file-history` stays behind. Answered by `SessionMoved` (also when it was there
    /// already) or `MoveSessionFailed`.
    MoveSession {
        id: String,
        config_dir: Option<String>,
    },
    SessionMoved {
        id: String,
        config_dir: Option<String>,
    },
    MoveSessionFailed {
        id: String,
        message: String,
    },
    /// App → service, on a channel the app picks for a new terminal (32.8q, #37): goes on with
    /// the listed session `id` in a terminal of its own, `cols`×`rows`, or starts a new session
    /// from it (`fork`). The service picks the Claude account: the one asked (`account`, "Continue
    /// in"), else its project's space's when `claude.share_sessions` is on, else the one it ran
    /// as; a session running (in Hive or outside), or resumed from a remote app, stays its own.
    /// Its log moves into that account's folder first. Refused, unless forked, while it runs.
    /// Answered on that channel by `TerminalOpened`, then the terminal's output (its resume
    /// command typed into it), or by `ResumeSessionFailed`.
    ResumeSession {
        id: String,
        fork: bool,
        #[serde(default)]
        account: Option<AccountDir>,
        /// Only typed (38.13): the user presses Enter.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        typed: bool,
        cols: u16,
        rows: u16,
    },
    /// Service → app, on the channel of its `ResumeSession`: no terminal opened, and why.
    ResumeSessionFailed {
        id: String,
        message: String,
    },
    /// App → service (27.5): who wrote `line` (1-based) of `path` in the followed `worktree`, on
    /// its `side`: the file as it is now, or the diff's old side at `base`. Answered by
    /// `LineAuthor`. What Hive recorded is advisory, never proof.
    WhoWrote {
        worktree: String,
        path: String,
        line: u32,
        side: LineSide,
        base: DiffBase,
    },
    LineAuthor {
        worktree: String,
        path: String,
        line: u32,
        side: LineSide,
        origin: LineOrigin,
    },
    /// App → service (27.5): the files the session `id` changed, as Hive recorded its edits.
    /// Answered by `SessionFiles`.
    ListSessionFiles {
        id: String,
    },
    /// The most recently changed first, at most the service's cap (`truncated` when more).
    SessionFiles {
        id: String,
        files: Vec<SessionFile>,
        truncated: bool,
    },
    /// App → service (36.12), the owner's only: what the resume card of the session `id` shows,
    /// read from its log and Hive's snapshots now. Answered by `ResumeCard`.
    GetResumeCard {
        id: String,
    },
    /// App → service (37.13), the owner's only: the turns kept of the worktree `path` of a followed
    /// project and what its last restores replaced, answered by `Turns`.
    ListTurns {
        path: String,
    },
    /// The turns whose snapshot is kept of the worktree `path`, the latest first, and the files
    /// its last restores replaced (each can come back), the latest first; `error` when they
    /// cannot be told.
    Turns {
        path: String,
        turns: Vec<PastTurn>,
        saves: Vec<SavedFiles>,
        error: Option<String>,
    },
    /// App → service (37.13), the owner's only: what restoring the worktree `path`, or its one
    /// file `file`, to `from` would change. Nothing is changed. Answered by `RestorePlan`.
    PlanRestore {
        path: String,
        from: RestoreFrom,
        file: Option<String>,
    },
    /// What a `Restore` with this `token` changes (`files`) and what it leaves as it is though it
    /// differs (`kept`, each with why); `error` when it cannot be done now (an agent works there,
    /// a merge is in progress), then with no files.
    RestorePlan {
        path: String,
        from: RestoreFrom,
        file: Option<String>,
        files: Vec<RestoreFile>,
        kept: Vec<KeptFile>,
        token: String,
        error: Option<String>,
    },
    /// App → service (37.13), the owner's only: restore as the `RestorePlan` with `token` said,
    /// once the files it replaces are saved; refused when anything it lists changed since.
    /// Answered by `Restored`.
    Restore {
        path: String,
        from: RestoreFrom,
        file: Option<String>,
        token: String,
    },
    /// App → service (37.13), the owner's only: put back the files the restore `save` of the
    /// worktree `path` replaced, unless one of them changed since. Answered by `Restored`.
    UndoRestore {
        path: String,
        save: u64,
    },
    /// A restore, or the undo of one (`undone`), ended: `files` changed; `save` puts them back
    /// (`UndoRestore`), also when it stopped half way (`error`); `None` when nothing changed.
    Restored {
        path: String,
        files: u64,
        save: Option<u64>,
        undone: bool,
        error: Option<String>,
    },
    /// App → service (38.13), the owner's only: what archiving the worktree `path` would keep and
    /// what it would not. Nothing is changed. Answered by `ArchivePlan`.
    PlanArchive {
        path: String,
    },
    /// What an `ArchiveWorktree` of `path` with this `token` keeps: its `changed` uncommitted
    /// files, its `branch` (`None`: on none) and its last Claude session's `session` name; and
    /// what is lost (`not_kept`, each with why, and `more` not named; `notes`). `error` when it
    /// cannot be archived now.
    ArchivePlan {
        path: String,
        changed: u64,
        branch: Option<String>,
        session: Option<String>,
        not_kept: Vec<KeptFile>,
        more: u64,
        notes: Vec<String>,
        token: String,
        error: Option<String>,
    },
    /// App → service (38.13), the owner's only: archive the worktree `path` as the `ArchivePlan`
    /// with `token` said: its uncommitted work, branch and session are saved and read back, then
    /// the project's archive script runs and its folder is removed. Refused while a process works
    /// in it, or when the script fails, unless the user `accepted` that, which an earlier refusal
    /// told of (its `risk`). Answered by `WorktreeRemoved` or `ArchiveWorktreeFailed`, then
    /// `Archives`.
    ArchiveWorktree {
        path: String,
        token: String,
        accepted: Vec<ArchiveRisk>,
    },
    /// The worktree `path` was not archived, and is as it was unless `message`, shown as is, says
    /// otherwise. `risk`: what the user may go past (`ArchiveWorktree`'s `accepted`).
    ArchiveWorktreeFailed {
        path: String,
        message: String,
        risk: Option<ArchiveRisk>,
    },
    /// App → service (38.13), the owner's only: the archived worktrees. Answered by `Archives`.
    ListArchives,
    /// Every archived worktree, the latest first; `error` names those that cannot be read.
    Archives {
        archives: Vec<Archive>,
        error: Option<String>,
    },
    /// App → service (38.13), the owner's only: how the archive `id` would come back now. Nothing
    /// is changed. Answered by `ArchiveRestorePlan`.
    PlanArchiveRestore {
        id: u64,
    },
    /// The archive `id` comes back at `path`, on `branch` (`None`: on none), which are others
    /// than it had when those are taken: `notes` say so. `resume`: its Claude session, when it
    /// can go on there. `error` when it cannot come back now.
    ArchiveRestorePlan {
        id: u64,
        path: String,
        branch: Option<String>,
        resume: Option<String>,
        notes: Vec<String>,
        error: Option<String>,
    },
    /// App → service (38.13), the owner's only: make the archived worktree `id` again at `path`
    /// on `branch`, as its `ArchiveRestorePlan` said; refused when that changed. The archive
    /// stays. Answered by `WorktreeCreated`, then `Archives`, or by `ArchiveFailed`.
    RestoreArchive {
        id: u64,
        path: String,
        branch: Option<String>,
    },
    /// App → service (38.13), the owner's only: delete the archive `id` for good. Answered by
    /// `Archives` or `ArchiveFailed`.
    DeleteArchive {
        id: u64,
    },
    /// The archive `id` was not restored, not deleted, or left something behind once it was;
    /// `message` is shown as is.
    ArchiveFailed {
        id: u64,
        message: String,
    },
    /// App → service (38.13), the owner's only: measure the linked worktrees of `project`, one
    /// after the other. Answered by a `WorktreeUse` for each, until `StopMeasuring`, another
    /// `MeasureWorktrees` or the connection's end.
    MeasureWorktrees {
        project: String,
    },
    /// App → service (38.13): no more `WorktreeUse`.
    StopMeasuring,
    /// The worktree `path` takes `bytes` on disk (at least, when `partial`: it is too large to
    /// read whole) and was last used at `last_use_ms`; `idle`: long ago, and nothing runs in it.
    WorktreeUse {
        path: String,
        bytes: u64,
        partial: bool,
        last_use_ms: u64,
        idle: bool,
    },
    /// The last turn of the session `id`: the user's last prompt and Claude's last answer to it
    /// (each cleaned and cut at the service's cap; `None` when its log has none), and the files
    /// that turn changed (`None` when no snapshot was taken at its prompt).
    ResumeCard {
        id: String,
        prompt: Option<String>,
        answer: Option<String>,
        files: Option<TurnFiles>,
    },
    /// App → service (37.8), the owner's only: the timeline of the agent `id`, showing its turn
    /// `turn` (`TimelineTurn.n`), or the newest one, whichever that is, when `None`. Answered by
    /// `Timeline` now, and again when it changed, at most once a second, until
    /// `UnwatchTimeline`, another `WatchTimeline` or the connection's end.
    WatchTimeline {
        id: String,
        turn: Option<u64>,
    },
    /// App → service (37.8): no more `Timeline`.
    UnwatchTimeline,
    /// What the agent `id` did in its turns, and when (37.8). Never a teammate's.
    Timeline {
        id: String,
        timeline: Timeline,
    },
    /// App → service (36.12), the owner's only: the user's note on a session or a worktree is now
    /// `text`, one plain line cut at the service's cap; an empty one deletes it. Answered by
    /// `Notes` to every app of the owner's, or by `NoteFailed`.
    SetNote {
        target: NoteTarget,
        text: String,
    },
    /// Every note the user has (36.12), never a teammate's: sent after `welcome` when there are
    /// some, and whenever one changes.
    Notes {
        items: Vec<Note>,
    },
    /// No note was saved, and why (shown as is).
    NoteFailed {
        message: String,
    },
    /// App → service (37.7), the owner's only: sends `Resources` now and every two seconds, until
    /// `UnwatchResources` or the connection's end. Processes are read only meanwhile.
    WatchResources,
    /// App → service (37.7): no more `Resources`.
    UnwatchResources,
    /// What each open terminal's processes take of the machine (37.7), the busiest first, and
    /// the processes that closed terminals left behind. Never a teammate's.
    Resources {
        /// False where the service cannot read them (native Windows): the lists are empty, and
        /// it is sent once.
        available: bool,
        memory: MemoryKind,
        terminals: Vec<TerminalUse>,
        left: Vec<LeftProcess>,
        /// How many more were left behind than sent.
        left_more: u32,
    },
    /// App → service (37.7), the owner's only: ends one process of `Resources`' `left`, which must
    /// still be the same one (`pid` and `started`) and still left behind. Answered by
    /// `ProcessEnded`.
    EndProcess {
        pid: u32,
        started: u64,
    },
    /// The process is gone, or, with an `error`, was not ended, and why (shown as is).
    ProcessEnded {
        pid: u32,
        started: u64,
        error: Option<String>,
    },
    /// App → service: the lines of a followed worktree's files holding `query` (fixed string,
    /// any case; ignored and binary files skipped), answered by `SearchResults`.
    SearchFiles {
        worktree: String,
        query: String,
    },
    SearchResults {
        worktree: String,
        query: String,
        /// In path order, at most the service's cap.
        matches: Vec<SearchMatch>,
        /// There were more matches than the cap.
        truncated: bool,
        /// Why nothing could be searched.
        error: Option<String>,
    },
    /// App → service: the subfolders of the folder typed in a folder field, answered by `Dirs`.
    /// `path` is Linux, or Windows (`C:\Users\...`) when `windows`; empty is the home folder.
    /// Without a trailing separator, the folder holding the last name is listed. Hidden folders
    /// are listed when `hidden` or when that last name starts with `.`.
    ListDirs {
        path: String,
        windows: bool,
        #[serde(default)]
        hidden: bool,
    },
    Dirs {
        /// The request's `path`, or the home folder (ending with a separator) for an empty one.
        path: String,
        windows: bool,
        /// `path` as a Linux path, for `AddProject`.
        linux_path: Option<String>,
        /// The folder above the listed one, in the request's form; `None` at the top.
        parent: Option<String>,
        /// Sorted ignoring case, at most the service's cap; hidden ones only when asked.
        dirs: Vec<Dir>,
        /// Why nothing could be listed.
        error: Option<String>,
        /// Why a project in `linux_path` would be followed badly (a network or cloud folder,
        /// D18.9), shown as a warning; it can still be added.
        warning: Option<String>,
        /// `linux_path` is a Claude config folder: it holds `.claude.json` or `settings.json`.
        #[serde(default)]
        claude: bool,
    },
    /// App → service: one file of a worktree of a followed project for the viewer and diff
    /// (#31), answered by `File`. `path` is relative to the worktree and must stay inside it.
    /// Its base is the one `ListChanges` compares with for `base`; with `since_seen` (37.12),
    /// the text it was marked seen with against that base, when the service still has it.
    OpenFile {
        worktree: String,
        path: String,
        base: DiffBase,
        /// Left out when false.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        since_seen: bool,
    },
    /// A file's text on disk and at its base; both `None` when binary or too large.
    File {
        worktree: String,
        path: String,
        /// The text on disk; `None` when the file is gone.
        content: Option<String>,
        /// The text at the base (a renamed file's old path); `None` when the file is new or
        /// before the first commit.
        base: Option<String>,
        /// An opaque token for the bytes on disk, only compared for equality; `None` when
        /// they were not read (gone or too large).
        version: Option<String>,
        /// A NUL byte in the first 8000 bytes of either side, or not UTF-8.
        binary: bool,
        /// Over the service's size cap.
        too_large: bool,
        /// Why the file could not be read.
        error: Option<String>,
        /// The file on disk is an image or a PDF (24.2, 24.3), by its bytes, within its size
        /// cap: the viewer shows it through the app's `hive-file:` scheme.
        #[serde(default)]
        media: Option<Media>,
        /// A file outside the worktree a language server named as a definition (30.3, Q5):
        /// `path` is absolute; shown read-only, never edited or saved.
        #[serde(default)]
        external: bool,
        /// The answer to an `OpenFile` with `since_seen` (37.12): `base` is the text it was
        /// marked seen with; false when that text is no longer there, and `base` is the diff's
        /// base. Left out when it was not asked.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        since_seen: Option<bool>,
        /// As `version`, for the bytes at the base: what a `Moved` answer is about. Left out when
        /// there are none, or too many.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_version: Option<String>,
    },
    /// App → service (37.16), the owner's only: which lines of the diff of `path` against `base`
    /// left one place of the worktree's changes and arrived at another. Answered by `Moved`.
    GetMoved {
        worktree: String,
        path: String,
        base: DiffBase,
    },
    /// The blocks that moved from or to `path`, by their line. `base` is the one asked for;
    /// `version` and `base_version` are the texts they are in, as `File`'s: an answer about
    /// another base or other texts is not shown. `error` says why
    /// none was looked for (too much changed, or git failed); `too_large`, how many changed files
    /// were left out for their size, over what the diff shows.
    Moved {
        worktree: String,
        path: String,
        base: DiffBase,
        version: Option<String>,
        base_version: Option<String>,
        blocks: Vec<MovedBlock>,
        too_large: u32,
        error: Option<String>,
    },
    /// App → service: `len` bytes (at most [`READ_LIMIT`]) from `offset` of the file `path`
    /// of the worktree `token` names ([`Media::token`]), for the app's `hive-file:` scheme
    /// (24.2). The path is checked on every read as for `OpenFile`. Answered by `FileRange`
    /// with the same `id`, then, unless it has an `error`, a data frame on channel `id` with
    /// the bytes.
    ReadFile {
        id: u32,
        token: String,
        path: String,
        offset: u64,
        len: u32,
    },
    /// The file read: its whole `size`, its type `mime` (read from its bytes;
    /// `application/octet-stream` when not known) and `version`, which changes with the file.
    /// `error` says why nothing was read (no data frame follows then). Consumed by the app's
    /// Rust side, never forwarded to the UI.
    FileRange {
        id: u32,
        size: u64,
        mime: String,
        version: String,
        error: Option<String>,
    },
    /// App → service: a CSV or TSV file (23.6) of a worktree of a followed project as a table,
    /// read on disk; answered by `Table`. `path` as for `OpenFile`.
    OpenTable {
        worktree: String,
        path: String,
    },
    /// The file's sheets: one for a CSV or TSV file, empty when `error` says why it could not
    /// be read.
    Table {
        worktree: String,
        path: String,
        sheets: Vec<Sheet>,
        error: Option<String>,
    },
    /// App → service: `edit` made on the table of `content`, the text of the CSV or TSV file
    /// `path` being edited, which is not read or written on disk here (25.4); with no `edit`,
    /// that text's table. Answered by `TableEdited`.
    EditTable {
        worktree: String,
        path: String,
        content: String,
        edit: Option<TableEdit>,
    },
    /// The text after the edit and its table; both `None` when `error` says why nothing changed.
    TableEdited {
        worktree: String,
        path: String,
        content: Option<String>,
        sheet: Option<Sheet>,
        error: Option<String>,
    },
    /// App → service: write `content` over the file (3.5, #31), only if its bytes on disk
    /// still have `version` (`None`: the file must not exist). Answered by `FileSaved` or
    /// `SaveFailed`.
    SaveFile {
        worktree: String,
        path: String,
        content: String,
        version: Option<String>,
    },
    /// The file now holds the saved content; `version` is its new token.
    FileSaved {
        worktree: String,
        path: String,
        version: String,
    },
    /// Nothing was written.
    SaveFailed {
        worktree: String,
        path: String,
        error: SaveError,
        /// Shown as is.
        message: String,
    },
    /// App → service: create the empty file `name` in `folder` (relative to the worktree, empty
    /// for its root) (7.4). Never overwrites. Answered by `FileCreated` or `FileOpFailed`.
    CreateFile {
        worktree: String,
        folder: String,
        name: String,
    },
    /// The file was created at `path` (relative to the worktree).
    FileCreated {
        worktree: String,
        path: String,
    },
    /// App → service: rename the file or folder (9.1) `path` to `name` in the same folder
    /// (7.4). Never overwrites. Answered by `FileRenamed` or `FileOpFailed`.
    RenameFile {
        worktree: String,
        path: String,
        name: String,
    },
    /// The file or folder `path` is now `to` (relative to the worktree); for a folder, every
    /// path under `path` is now under `to`.
    FileRenamed {
        worktree: String,
        path: String,
        to: String,
    },
    /// App → service: move the file or folder (9.1) `path` into `folder` (relative to the
    /// worktree, empty for its root), keeping its name (8.3). Never overwrites. Answered by
    /// `FileRenamed` or `FileOpFailed`.
    MoveFile {
        worktree: String,
        path: String,
        folder: String,
    },
    /// App → service: create the folder `name` in `folder` (relative to the worktree, empty
    /// for its root) (8.3). Never over an existing entry. Answered by `FolderCreated` or
    /// `FileOpFailed`.
    CreateFolder {
        worktree: String,
        folder: String,
        name: String,
    },
    /// The folder was created at `path` (relative to the worktree).
    FolderCreated {
        worktree: String,
        path: String,
    },
    /// App → service: delete the file or folder `path` (relative to the worktree): to the
    /// Trash on macOS (D18.10e), for good elsewhere (9.29). Answered by `FileDeleted` or
    /// `FileOpFailed`.
    DeleteFile {
        worktree: String,
        path: String,
    },
    /// The file or folder `path` (as the app sent it) is gone, with everything under it.
    FileDeleted {
        worktree: String,
        path: String,
    },
    /// Nothing was created, renamed, moved or deleted. Shown as is.
    FileOpFailed {
        worktree: String,
        message: String,
    },
    /// App → service (30.2a): the editor shows `path` of the followed worktree `worktree` (the
    /// path rules of `open_file`), its buffer's text `text` (unsaved edits included; a text
    /// with a NUL or past [`CODE_TEXT_LIMIT`] UTF-16 units is never handed on). The service
    /// hands it to the language's server, started when the project is allowed and none runs.
    /// Sent again when the buffer takes a text that was not typed (a reload from disk, or
    /// "Reload" in the conflict banner) and when the link to the service is back (it forgot
    /// the file with the session); never on a save, the server having the buffer already.
    /// Answered by `CodeStatus` with `path`.
    CodeOpen {
        worktree: String,
        path: String,
        text: String,
    },
    /// App → service (30.2a): the buffer's edits since the last `code_edit` of this open file
    /// (or its `code_open`), applied in order, each on the text the one before it left (as
    /// LSP's `contentChanges`), offsets in UTF-16 code units. `seq` grows with each message; at
    /// most [`CODE_CHANGES`] changes and [`CODE_EDIT_TEXT`] bytes of text in one.
    CodeEdit {
        worktree: String,
        path: String,
        seq: u64,
        changes: Vec<CodeChange>,
    },
    /// App → service (30.2a): the editor no longer shows `path`.
    CodeClose {
        worktree: String,
        path: String,
    },
    /// Service → app (30.4b): the diagnostics of the open file `path`, at the session's edit
    /// `seq` (offsets in that text's UTF-16 units), each time its server's change; sent to the
    /// sessions that have it open only, empty once they are gone (the server stopped, the
    /// language's diagnostics turned off). At most [`CODE_DIAGNOSTICS`] items. `hidden`
    /// (38.21c): why the service shows none of what the server says, for people; `items` is empty.
    CodeDiagnostics {
        worktree: String,
        path: String,
        seq: u64,
        items: Vec<CodeDiagnostic>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hidden: Option<String>,
    },
    /// The state of a worktree's language server (30.2a, spike §6.6): sent to every app when it
    /// changes, and as the answer to `code_open` (with that `path`; `language` `None` when no
    /// server is known for the file's type, `state` `unsupported`). `message` is the line the
    /// file's header shows ("Rust: indexing…", "No Rust server: rust-analyzer not found on
    /// PATH"); `progress` is the server's own (`$/progress`), while indexing, or how far a
    /// download is ("6.1 of 14.6 MB"); `help` is what the line's buttons act on (38.21d).
    CodeStatus {
        worktree: String,
        /// The worktree's project, for `trust_project`.
        project: String,
        path: Option<String>,
        language: Option<String>,
        state: CodeState,
        message: Option<String>,
        progress: Option<String>,
        #[serde(default)]
        help: Option<CodeHelp>,
    },
    /// App → service (30.2a): start the worktree's `language` server again (the header's
    /// "Restart"), its crash count forgotten. Answered by `CodeStatus`.
    RestartCodeServer {
        worktree: String,
        language: String,
    },
    /// App → service (30.2a, Q4; 38.21d): whether `language`'s server may run in the followed
    /// project `project`, kept as `projects.<id>.code_languages`; answered by `Settings` to
    /// every app; servers start (allowed) or stop (not) at once. Without a `language`, the
    /// project's one answer for all (`projects.<id>.code`): refused, no server of any language
    /// starts there; allowed, that refusal is taken back and each language has its own answer.
    TrustProject {
        project: String,
        #[serde(default)]
        language: Option<String>,
        allowed: bool,
    },
    /// App → service (38.21c): "Show errors" of a file whose diagnostics are hidden
    /// (`CodeDiagnostics::hidden`): those of `language`'s files in `worktree` come as any other's
    /// from now on.
    ShowCodeErrors {
        worktree: String,
        language: String,
    },
    /// App → service (38.21d): "Not now" to the offer of `language`'s server
    /// ([`CodeState::Offer`]): it goes, for every app. It was made its one time already.
    DismissCodeOffer {
        language: String,
    },
    /// App → service (38.21d): the languages whose server may be installed, and each project's
    /// answers, for the palette and Settings → Plugins. Answered by `CodeLanguages`.
    ListCodeLanguages,
    /// The answer to `list_code_languages`.
    CodeLanguages {
        /// The languages Hive can install a server for and none was found of.
        available: Vec<CodeLanguage>,
        projects: Vec<CodeProject>,
    },
    /// App → service (30.2a): the last of the server's error output (the header's "Show log").
    /// Answered by `CodeLog`.
    GetCodeLog {
        worktree: String,
        language: String,
    },
    /// The last [`CODE_LOG_LIMIT`] bytes of the server's error output, empty when none ran.
    CodeLog {
        worktree: String,
        language: String,
        text: String,
    },
    /// App → service (30.2a): the language servers found on the service's login `PATH`, for
    /// Settings' Code intelligence section. Answered by `CodeServers`.
    ListCodeServers,
    /// One per language Hive knows a server for, and the settings' own (`code.servers`).
    CodeServers {
        servers: Vec<CodeServerInfo>,
    },
    /// App → service (30.4a): the server's type and docs for the name at `at` (a UTF-16 offset)
    /// of the open file `path`, in its text at `seq` (its last `code_edit`'s, 0 after
    /// `code_open`). Answered by `HoverInfo` with `id`.
    Hover {
        id: u64,
        worktree: String,
        path: String,
        seq: u64,
        at: u32,
    },
    /// The answer to `hover` `id` (30.4a): the server's text as Markdown, at most
    /// [`HOVER_LIMIT`] bytes; empty when there is none to show (no server, one that cannot
    /// hover, a text that changed since, a failure). `range` is the name it is about, when the
    /// server said.
    HoverInfo {
        id: u64,
        markdown: String,
        range: Option<CodeRange>,
    },
    /// App → service (31.5): the file's server's completions at `at` (a UTF-16 offset) of the
    /// open file `path`, in its text at `seq`; `explicit` when the keymap's "complete" asked
    /// (Ctrl+Space), else asked while typing. Answered by `Completions` with `id`, nothing when
    /// the text moved past `seq` or it was cancelled.
    Complete {
        id: u64,
        worktree: String,
        path: String,
        seq: u64,
        at: u32,
        explicit: bool,
    },
    /// The answer to `complete` `id` (31.5): at most [`COMPLETION_ITEMS`] items in the server's
    /// order, those the word typed before `at` matches; `from` is where that word starts.
    /// `incomplete` when typing more is to ask again (the server said so, or the list was
    /// cut). No items when there is nothing to offer (no server, one that cannot complete, no
    /// word or trigger character before `at`, a failure).
    Completions {
        id: u64,
        from: u32,
        items: Vec<CompletionItem>,
        incomplete: bool,
    },
    /// App → service (31.5): the docs of item `index` of the completion `completion` (its
    /// `complete`'s id) of the open file `path`, in its text at `seq`: the item the popup
    /// selected. Answered by `CompletionDoc` with `id`, nothing when the text moved past `seq`
    /// or it was cancelled.
    ResolveCompletion {
        id: u64,
        worktree: String,
        path: String,
        seq: u64,
        completion: u64,
        index: u32,
    },
    /// The answer to `resolve_completion` `id` (31.5): the item's detail and docs as Markdown,
    /// at most [`COMPLETION_DOC_LIMIT`] bytes (empty when there are none), and its further
    /// edits of the file (an import) as offsets of the text at `seq`.
    CompletionDoc {
        id: u64,
        markdown: String,
        edits: Vec<CodeChange>,
    },
    /// App → service (30.2b): the occurrences in the open file `path` of the symbol at the
    /// UTF-16 offset `at` of its text at the session's edit `seq` (`documentHighlight`).
    /// Answered by `Occurrences` with the same `id`, nothing when the text moved past `seq` or
    /// it was cancelled.
    FindOccurrences {
        id: u64,
        worktree: String,
        path: String,
        seq: u64,
        at: u32,
    },
    /// The occurrences `FindOccurrences` `id` asked for, at most [`OCCURRENCES_LIMIT`], each a
    /// UTF-16 range of the text at its `seq`; `source` `text` with none when no server answers
    /// for the file (none, not ready, or without `documentHighlight`): the editor finds the
    /// whole-word matches itself (Q3).
    Occurrences {
        id: u64,
        ranges: Vec<CodeRange>,
        source: CodeSource,
    },
    /// App → service (30.2b): the query `id` (any of the app's code queries: hover,
    /// occurrences…) is no longer wanted; its server is sent `$/cancelRequest`. Nothing is
    /// answered.
    CancelQuery {
        id: u64,
    },
    /// App → service (30.4c): the symbols of `path`, open in the editor at its edit `seq`
    /// (LSP's `documentSymbol`). Answered by `Symbols` with the same `id`.
    Outline {
        id: u64,
        worktree: String,
        path: String,
        seq: u64,
    },
    /// The file's symbols in document order, a nested one after its parent with one more
    /// `depth`; at most [`CODE_SYMBOLS`] (`truncated` when the server listed more). `error`
    /// says why there are none: no server answers for the file, or it failed.
    Symbols {
        id: u64,
        items: Vec<CodeSymbol>,
        truncated: bool,
        error: Option<String>,
    },
    /// App → service (30.3): every reference across the worktree to the symbol at the UTF-16
    /// offset `at` of the open file `path`, in its text at `seq`; `symbol` is the word there
    /// (the panel's title, and what the text search looks for when no server answers: 1 to 256
    /// bytes on one line). Answered by `References` with the same `id`, nothing when the text
    /// moved past `seq` or it was cancelled.
    FindReferences {
        id: u64,
        worktree: String,
        path: String,
        seq: u64,
        at: u32,
        symbol: String,
    },
    /// The references `FindReferences` `id` asked for, grouped by file in path order, at most
    /// [`REFERENCES_LIMIT`] (`truncated` when there were more), each file inside the worktree.
    /// `source` `server` from the language server; `text` from `git grep -w -F` when no server
    /// answers for the file (the panel says "Text matches for …"). `error` says why nothing
    /// could be searched.
    References {
        id: u64,
        symbol: String,
        files: Vec<ReferenceFile>,
        source: CodeSource,
        truncated: bool,
        error: Option<String>,
    },
    /// App → service (30.3): where the symbol at the UTF-16 offset `at` of the open file `path`
    /// (its text at `seq`) is defined. Answered by `Definition` with the same `id`, nothing when
    /// the text moved past `seq` or it was cancelled.
    FindDefinition {
        id: u64,
        worktree: String,
        path: String,
        seq: u64,
        at: u32,
    },
    /// The definitions `FindDefinition` `id` asked for, at most [`DEFINITIONS_LIMIT`]; none
    /// when no server answers for the file or it knows none. One outside the worktree is
    /// `external`, its path absolute: `open_file` reads it, read-only, for this app alone (Q5).
    Definition {
        id: u64,
        locations: Vec<DefinitionLocation>,
    },
    /// App → service: where Windows sees this file, to open it with its default app; an empty
    /// `path` is the worktree's folder, for the Windows Explorer. With `reveal`, a file or
    /// folder to show in the Explorer or the Finder, never to open (D19.1). Answered by
    /// `EditorTarget`.
    OpenInEditor {
        worktree: String,
        path: String,
        #[serde(default)]
        reveal: bool,
    },
    /// The file's Windows path (`wslpath -w`), or why it cannot be opened; `reveal` as asked
    /// (a path checked only to be revealed).
    EditorTarget {
        worktree: String,
        path: String,
        reveal: bool,
        windows_path: Option<String>,
        error: Option<String>,
    },
    /// App → service: the settings; answered by `Settings`.
    GetSettings,
    /// App → service: the UI was reloaded over the same connection (18.21): every live agent
    /// again, as right after `Welcome` (`AgentDetected` first), and the session usage.
    Resync,
    /// The service's settings (`~/.hive/settings.json`): sent to the app right
    /// after `Welcome`, and in answer to `GetSettings` and to a saved `SetSettings`.
    /// `problems`: one line per problem of a setting that is ignored but never refuses the
    /// file: the keymap's (`keymap…`, [`keymap::check`]), then the alert rules'
    /// (`agents.alert_rules…`, 37.9); empty when none.
    Settings {
        settings: Settings,
        #[serde(default)]
        problems: Vec<String>,
    },
    /// App → service: checks and saves the whole settings; answered by `Settings`, or by
    /// `SettingsFailed` with nothing saved.
    SetSettings {
        settings: Settings,
    },
    /// App → service: a new Claude account named `name` (22.3, D22.1) whose folder Hive makes,
    /// `accounts/<slug>` in Hive's folder (mode 0700); answered by `Settings`, or by
    /// `SettingsFailed` with nothing made (a taken folder, or a name with no letter or digit).
    CreateAccount {
        name: String,
    },
    /// App → service: removes the Claude account whose folder is `config_dir` (22.3), and then
    /// deletes that folder when `delete_folder` and Hive made it (a folder Hive did not make is
    /// never deleted). Answered by `Settings`, then by `SettingsFailed` when the folder could
    /// not be deleted; by `SettingsFailed` alone with nothing removed.
    RemoveAccount {
        config_dir: String,
        delete_folder: bool,
    },
    /// Settings not saved (a value out of range, or the write failed), or a settings file
    /// ignored for being invalid (sent after `Settings`, which then holds the defaults).
    /// Shown as is.
    SettingsFailed {
        message: String,
    },
    /// Service → app (30.5): the themes Settings → Appearance lists, built-ins first, then
    /// `~/.hive/themes/<id>.json` by id. `problems`: the folder's own, one line each (a file
    /// name that is not an id, a built-in's id, more files than are read); empty when none.
    Themes {
        themes: Vec<theme::ThemeInfo>,
        #[serde(default)]
        problems: Vec<String>,
    },
    /// Service → app (30.5): the theme to show. A named theme fills the slot of its appearance
    /// and `shown` names that slot; with `system` both are filled and `shown` is `system`, so
    /// the app follows the system's appearance without asking.
    Theme {
        shown: theme::Shown,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dark: Option<Box<theme::ResolvedTheme>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        light: Option<Box<theme::ResolvedTheme>>,
    },
    /// Service → app (31.2a): the plugins Settings → Plugins lists, by id: those of
    /// `~/.hive/plugins/<id>/` and those loaded in place (`dev`). Sent after the themes, and
    /// again when they change; never by a remote service (plugins are this Mac's).
    Plugins {
        plugins: Vec<plugin::PluginInfo>,
    },
    /// Service → app (31.2a): every problem of the plugins, one line each: a plugin's (its
    /// manifest, a file, a limit), or the folder's and `plugins.json`'s (`plugin` empty).
    /// Empty when none. Sent after `plugins`, and again when they change.
    PluginProblems {
        problems: Vec<plugin::PluginProblem>,
    },
    /// App → service (31.2i): fetch and check a plugin, nothing installed yet. Answered by
    /// `PluginReview` (the install dialog) or `PluginFailed`.
    PluginInstall {
        from: plugin::PluginFrom,
    },
    /// `hive plugin dev <folder>` → service (31.2i, a hook-role connection): load the plugin in
    /// place from `folder`. Answered to the CLI by `PluginReview` or `PluginFailed`; the review
    /// also goes to the apps, where the user confirms it.
    PluginDev {
        folder: String,
    },
    /// Service → app (31.2i): the install dialog of a plugin fetched and checked.
    PluginReview {
        review: plugin::PluginReview,
    },
    /// App → service (31.2i): install the plugin of `review` and grant what it asks. Answered by
    /// `Plugins` (to every app) or `PluginFailed`.
    PluginConfirm {
        review: u64,
    },
    /// App → service (31.2i): drop the plugin of `review`, nothing installed. No answer.
    PluginCancel {
        review: u64,
    },
    /// App → service (31.2i): remove plugin `id`, its folder (never a dev plugin's own), data
    /// and grants. Answered by `Plugins` or `PluginFailed`.
    PluginRemove {
        id: String,
    },
    /// App → service (31.2i): switch plugin `id` on or off. Answered by `Plugins` or
    /// `PluginFailed`.
    PluginEnable {
        id: String,
        enabled: bool,
    },
    /// App → service (31.2i): grant or revoke one permission of plugin `id`, as its manifest
    /// asks it. Answered by `Plugins` or `PluginFailed`.
    PluginGrant {
        id: String,
        permission: plugin::PluginPermission,
        granted: bool,
    },
    /// App → service (31.2i): ask each plugin installed from Git for a newer tag. Answered by
    /// `PluginUpdates`.
    PluginCheckUpdates,
    /// Service → app (31.2i): the newer tags found, and why a plugin could not be asked.
    PluginUpdates {
        updates: Vec<plugin::PluginUpdate>,
        problems: Vec<String>,
    },
    /// Service → app or CLI (31.2i): why a plugin request did nothing. Shown as is.
    PluginFailed {
        message: String,
    },
    /// App → service (31.2i): the last of plugin `id`'s log (Settings → Plugins' "Log").
    /// Answered by `PluginLog`.
    GetPluginLog {
        id: String,
    },
    /// The last 64 KiB of plugin `id`'s log (31.2f: its code's error output and `log` calls),
    /// control and invisible characters as spaces; empty when its code has not run.
    PluginLog {
        id: String,
        text: String,
    },
    /// App → service (38.21a): the servers' store. Answered by `StoredServers`, or by
    /// `PluginFailed` from a remote service.
    ListStoredServers,
    /// Service → app (38.21a): every language server Hive can download, by plugin id.
    StoredServers {
        servers: Vec<servers::StoredServer>,
    },
    /// App → service (38.21a): the user clicked Install, Update or Try again: download, check
    /// and unpack `plugin`'s server. One already on its way is joined. Told by `StoredServer`
    /// (to every app) as it goes; refused by `PluginFailed`.
    InstallServer {
        plugin: String,
    },
    /// App → service (38.21a): stop `plugin`'s download and delete what arrived. Told by
    /// `StoredServer`; nothing when none is on its way.
    CancelServer {
        plugin: String,
    },
    /// App → service (38.21a): delete `plugin`'s server, its download stopped first. Told by
    /// `StoredServer`; refused by `PluginFailed`.
    RemoveServer {
        plugin: String,
    },
    /// Service → app (38.21a): one server of the store, as it is now: sent as its download goes
    /// (at most four times a second), when it ends and when it is removed.
    StoredServer {
        server: servers::StoredServer,
    },
    /// Service → app (31.2e, spike §5.5): the layout to show, every enabled plugin's changes in
    /// plugin id order and then the user's own `layout` merged. `slots`: each slot's elements in
    /// order (a hidden one is in none); `changes`: the last change of each element, by whom;
    /// `problems`: the user's `layout`'s (a plugin's are in `plugin_problems`). The app applies
    /// it as order and visibility, nothing else. Sent after `plugin_problems`, and again when it
    /// changes; never by a remote service.
    Layout {
        slots: BTreeMap<String, Vec<String>>,
        changes: Vec<plugin::LayoutChange>,
        problems: Vec<String>,
    },
    /// Service → app (31.2b): the grammars of the plugins in use (switched on and usable), by
    /// plugin id then file, for the editor's languages. Sent after `plugin_problems`, and again
    /// when they change; never by a remote service.
    PluginGrammars {
        grammars: Vec<plugin::PluginGrammar>,
    },
    /// App → service (31.2d, spike §5.4): run the command `command` of the plugin `plugin` (its
    /// palette row or its keymap chord). `host` and `worktree` are where the user is, the
    /// plugin's context: the shown host's alias (`None`: this Mac) and the selected worktree's
    /// path (`None`: none selected). Answered by `PluginCommandFailed` when it cannot run;
    /// until `hive-plugins` (31.2f) runs a plugin's code, always.
    RunPluginCommand {
        plugin: String,
        command: String,
        host: Option<String>,
        worktree: Option<String>,
    },
    /// Service → app (31.2d): the command `command` of `plugin` did not run; `message` says
    /// why, shown as is.
    PluginCommandFailed {
        plugin: String,
        command: String,
        message: String,
    },
    /// App → service (39.12f): the Plugins window opened, "Try again", or the app's daily check (`why`):
    /// answered at once by `PluginList` as Hive has it, and again once it was read from the network,
    /// when it is due. A daily one is not answered: only what changes is told. To the local service
    /// only.
    ReadPluginList {
        why: plugin::list::ListRead,
    },
    /// Service → app (39.12f): Hive's signed list: the answer to `ReadPluginList`, and every time it
    /// or what is installed of it changes, to every app once one asked for it.
    PluginList {
        list: plugin::list::PluginList,
    },
    /// App → service (39.12f): the user clicked Install or Update of the listed plugin `id`, whose
    /// page said `shown` ([`plugin::list::ListedPlugin::shown`]). The list is read anew first:
    /// nothing is installed when it cannot be, when the plugin was withdrawn, or when it no longer
    /// says what was shown. Told by `ListedPlugin`; its server's download by `StoredServer`.
    InstallListed {
        id: String,
        shown: String,
    },
    /// App → service (39.12f): the user clicked Cancel on the page of the listed plugin `id`: its
    /// install ends wherever it is, the list being read, its files cloned or its server downloaded.
    /// `ListedPlugin` tells once it has ended, with no failure. Nothing when none is on its way.
    CancelListed {
        id: String,
    },
    /// Service → app (39.12f): one plugin of the list changed: its install starts, ends or fails.
    /// To every app once one asked for the list.
    ListedPlugin {
        plugin: plugin::list::ListedPlugin,
    },
    /// Service → app, and app → a remote service (39.12f, §8): everything withdrawn from the list, the
    /// whole of it each time. The local service sends it to each app that connects, before anything
    /// else about plugins, and when it changes; the app gives it as it is to each remote host it is
    /// connected to, first thing. A remote service stops the servers it names and starts none
    /// of them again; the local one, which reads the list itself, ignores it. `serial` is the list's:
    /// a remote service ignores one lower than what it holds.
    PluginWithdrawals {
        serial: u64,
        withdrawals: Vec<plugin::list::Withdrawal>,
    },
    /// App → service (31.2h, spike §5.4): the plugin views and status items the app shows now,
    /// each with where the user is (its context): the open panel view, the tab shown, the status
    /// bar's items. Each one newly shown, or shown somewhere else, is rendered and answered by
    /// `PluginView`; one no longer shown is forgotten, and its plugin may stop once none of its
    /// own is shown. The whole list each time, to the local service only.
    ShowPluginViews {
        shown: Vec<plugin::view::ShownView>,
    },
    /// App → service (31.2h): the user clicked `action` (a button's, or a row's) of the view
    /// `view` of `plugin`, with where the user is. Its plugin's `on-action` runs; the view is
    /// then rendered again. Answered by `PluginActionFailed` when it fails.
    PluginAction {
        plugin: String,
        view: String,
        action: String,
        host: Option<String>,
        worktree: Option<String>,
    },
    /// Service → app (31.2h): what the view or status item shows at `place` (its plugin, its
    /// id, and where: nested, so its `host` is never read as the message's sender): its tree,
    /// its status, or why it has neither, as the service checked and capped it. Sent when it is
    /// shown, after an action, and when the plugin asks.
    PluginView {
        place: plugin::view::ShownView,
        content: plugin::view::ViewContent,
    },
    /// Service → app (31.2h): an action of the view `view` of `plugin` failed; `message` says
    /// why, shown in the view until it is rendered again.
    PluginActionFailed {
        plugin: String,
        view: String,
        message: String,
    },
    /// App → service (30.5c): the themes; answered by `Themes` (the built-ins only on a remote
    /// service, which reads no themes).
    ListThemes,
    /// App → service (30.5c, "New theme…"): writes `~/.hive/themes/<id>.json` named `name`,
    /// extending `extends` (the theme shown) with no colour of its own yet, never over an
    /// existing file. Answered by `Themes` (with it, when one was written), then by
    /// `EditorTarget` (empty `worktree`, `path` `themes/<id>.json`) to open it, its `error`
    /// saying why nothing was written. A remote service has no themes: always that `error`.
    CreateTheme {
        id: String,
        name: String,
        extends: String,
    },
    /// App → service (30.5c, "Edit theme"): open a user theme's file in the editor. Answered by
    /// `EditorTarget` (empty `worktree`, `path` `themes/<id>.json`); a built-in, a missing file
    /// or one the system might run (executable) is its `error`.
    OpenTheme {
        id: String,
    },
    /// App → service (30.5c): open the themes folder in the file manager, made when missing
    /// (never a bundle the system might run). Answered by `EditorTarget` with an empty
    /// `worktree` and the `path` `themes`.
    OpenThemesFolder,
    /// App → service (29.12): Settings → Sharing of a remote Linux service. Answered by
    /// `Sharing`.
    GetSharing,
    /// App → service (29.12): checks and saves the whole Sharing settings, then opens, changes or
    /// closes the shared socket to match. Answered by `Sharing`, or by `SharingFailed` with
    /// nothing saved.
    SetSharing {
        sharing: Sharing,
    },
    /// Settings → Sharing of this service (29.12), in answer to `GetSharing` and to a saved
    /// `SetSharing`: the settings, the owner's login name (what a teammate joins with), the
    /// owner's Unix groups (the ones a socket may be shared to), the spaces, and `unavailable`
    /// (why this service cannot be shared: a local one, or not Linux) or `error` (why sharing
    /// is on but its socket could not be opened, e.g. a planted folder), each null when none.
    Sharing {
        sharing: Sharing,
        owner: String,
        groups: Vec<String>,
        spaces: Vec<SpaceChoice>,
        unavailable: Option<String>,
        error: Option<String>,
    },
    /// The Sharing settings were not saved (29.12): why, shown as is.
    SharingFailed {
        message: String,
    },
    /// A shared service has no seat for this teammate's app now (29.12: 8 teammates, or 2 apps
    /// of theirs, connected already); the connection is closed after it, and the link tries
    /// again later. Sent instead of `welcome`.
    Busy {
        message: String,
    },
    /// The answer to a request this connection's role may not make (29.13, the role table of
    /// `docs/spike/multiplayer.md` §3): `request` is its type (`save_file`, …). Checked before
    /// any work; the app shows it, it is never silent.
    NotAllowed {
        request: String,
    },
    /// A teammate's connection went past a cap of the service's (29.13, D29.10: its queue, or its
    /// rate of messages) and is closed after it: `message` says which. The app side ends the link
    /// as `disconnected {kind: limit}`, never the UI.
    Limit {
        message: String,
    },
    /// App → service: open the settings file in the user's editor, first writing the settings
    /// in use when there is no file yet. Answered by `EditorTarget` with an empty `worktree`
    /// and `path`.
    OpenSettingsFile,
    /// App → service: what the settings' About section shows. Answered by `Diagnostics`.
    GetDiagnostics,
    Diagnostics {
        /// The settings file (`~/.hive/settings.json`).
        settings_file: String,
        /// The `claude` wrapper Hive terminals run first.
        wrapper: String,
        /// The `claude` the wrapper runs, as found on the service's `PATH`; `None` when none is.
        claude: Option<String>,
        /// Why the service runs no git (Apple's Command Line Tools missing, D18.3); `None`
        /// when git runs.
        git_error: Option<String>,
    },
    /// App → service: what the folder every Claude account shares holds (21.9, D22.4), made
    /// when missing. Answered by `Shared`.
    GetShared,
    /// The shared folder (`<data>/hive/shared`), a Claude Code plugin the `claude` wrapper
    /// passes with `--plugin-dir` to every account's `claude` in Hive's terminals: the names
    /// of its skills, agents, commands and MCP servers, each sorted, checked and capped.
    Shared {
        folder: String,
        /// The plugin's name, which its skills, agents and commands are named under
        /// (`/<plugin>:<skill>`).
        plugin: String,
        skills: Vec<String>,
        agents: Vec<String>,
        commands: Vec<String>,
        mcp_servers: Vec<String>,
        /// Why the folder could not be made or read, or its `.mcp.json` was not understood.
        error: Option<String>,
        /// Whether each account (the settings' accounts, in their order, but one whose folder is
        /// `~/.claude` itself) reads the user's `~/.claude/CLAUDE.md` (33.22). The answer to
        /// `import_instructions` for a folder left out (no account has it, or it is `~/.claude`
        /// itself) ends with one `Unreadable` entry for that folder, its `error` saying why.
        #[serde(default)]
        instructions: Vec<AccountInstructions>,
    },
    /// App → service: open the shared folder in the file manager, made when missing.
    /// Answered by `EditorTarget` with an empty `worktree` and the `path` `shared`.
    OpenShared,
    /// App → service (33.22): add the line `@~/.claude/CLAUDE.md` at the top of the `CLAUDE.md`
    /// of the account whose folder is `config_dir`, or make that file with it when there is
    /// none: the only write Hive makes to an account's existing `CLAUDE.md`, on the user's
    /// click. Answered by `Shared`, the account's `error` saying why it was not done.
    ImportInstructions {
        config_dir: String,
    },
    /// App → service (23.5, D22.17): what uninstalling Hive would remove. `keep_data` keeps the
    /// settings, spaces and accounts (only the app, the service's program files, the shortcut,
    /// caches and logs go); `accounts` also takes the Claude account folders Hive made (22.3),
    /// never with `keep_data`. `app` is the app's own bundle (`Hive.app`), set by the app side,
    /// never by the UI. Answered by `UninstallList`.
    ListUninstall {
        keep_data: bool,
        accounts: bool,
        app: Option<String>,
    },
    /// What `uninstall` with the same choices removes, in the order it goes (`Hive.app` last);
    /// `account_folders` are the account folders Hive made, whether they go or not, for the
    /// dialog's box. Only what exists is listed.
    UninstallList {
        keep_data: bool,
        accounts: bool,
        items: Vec<UninstallItem>,
        account_folders: Vec<String>,
    },
    /// App → service: uninstall Hive with these choices (as `list_uninstall`). The service
    /// stops every terminal and stops serving, moves what `uninstall_list` names to the Trash
    /// (on Linux, deletes it), answers `Uninstalled`, then ends when the app disconnects.
    /// Every request after it is ignored.
    Uninstall {
        keep_data: bool,
        accounts: bool,
        app: Option<String>,
    },
    /// Hive is uninstalled: `failed` is what could not go, with why; the app then quits.
    Uninstalled {
        failed: Vec<UninstallFailure>,
    },
    Error {
        message: String,
    },
}

/// One thing uninstalling removes (23.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UninstallItem {
    pub path: String,
    pub kind: UninstallKind,
}

/// What an [`UninstallItem`] is, for the dialog's grouping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UninstallKind {
    /// The settings, spaces and the rest of Hive's folder (kept by `keep_data`).
    Data,
    /// A Claude account folder Hive made (22.3).
    Account,
    /// The service's program files (`bin/`, the shell startup files, the hooks settings) and
    /// the `~/.local/bin/hive` shortcut.
    Program,
    /// Caches, logs and the runtime folder.
    Cache,
    /// The app itself.
    App,
}

/// An [`UninstallItem`] that could not go.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UninstallFailure {
    pub path: String,
    pub error: String,
}

impl Control {
    pub fn hello(role: Role, version: &str) -> Self {
        Self::Hello {
            protocol: PROTOCOL_VERSION,
            version: version.to_owned(),
            role,
            keep_secs: None,
            app_id: None,
        }
    }
}

/// The user's settings. Every field has a default, so a partial (or older) file reads fine;
/// unknown keys are ignored. Ranges are checked by the service (`hive::settings`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub terminal: TerminalSettings,
    pub appearance: AppearanceSettings,
    pub notifications: NotificationSettings,
    pub agents: AgentSettings,
    pub worktrees: WorktreeSettings,
    /// By project id (its path).
    pub projects: BTreeMap<String, ProjectSettings>,
    pub claude: ClaudeSettings,
    pub gh: GhSettings,
    pub remote: RemoteSettings,
    /// The user's shortcuts (28.7): only their changes to #35's defaults.
    pub keymap: keymap::Keymap,
    /// Code intelligence's language servers (30.2a).
    pub code: CodeSettings,
    /// The user's own layout changes (31.2e), applied after the plugins'.
    pub layout: plugin::LayoutSettings,
    /// Each plugin's own settings, by its id (31.2g, `docs/spike/plugins.md` §5.7, Q10): what
    /// the user set of the keys its manifest declares. Never a `secret` (the Keychain's).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub plugins: BTreeMap<String, plugin::PluginSettings>,
}

/// The remote hosts the app connects to over ssh (26.17), kept in the local service's settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RemoteSettings {
    /// Each an alias of the user's `~/.ssh/config` ([`check_host`]), in order, at most
    /// [`HOST_LIMIT`] with `joined`.
    pub hosts: Vec<String>,
    /// How long a remote service keeps its terminals after the link drops (Q3), 1 to 10080
    /// minutes (7 days).
    pub keep_minutes: u32,
    /// Someone else's Hive the user joins (29.12, "Join someone's Hive"), in order.
    pub joined: Vec<JoinedHost>,
}

/// Someone else's Hive on a host (29.12): the user's own ssh alias of that host (their own
/// login there) and the login name of the Hive's owner. The link runs the user's own
/// `hive bridge --join <owner>` there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinedHost {
    pub alias: String,
    pub owner: String,
}

impl JoinedHost {
    /// How the app names its link and its host: `<owner>@<alias>`.
    pub fn name(&self) -> String {
        format!("{}@{}", self.owner, self.alias)
    }
}

/// Settings → Sharing of a remote Linux service (29.12, `docs/spike/multiplayer.md` §3): kept
/// by that service (`sharing.json` in its Hive folder), never by the app. Off by default.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Sharing {
    /// Whether the shared socket is open.
    pub on: bool,
    /// The Unix group that may reach the shared socket: one of the owner's own groups.
    pub group: String,
    /// The ids of the spaces teammates see.
    pub spaces: Vec<String>,
    /// The people who may join, at most [`PEOPLE_LIMIT`]; anyone else is refused.
    pub people: Vec<Person>,
}

/// A teammate on the Sharing list (29.12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    /// Their login name on the host ([`check_login`]), the name the kernel gives their
    /// connection.
    pub login: String,
    /// How Hive shows them, at most [`DISPLAY_LIMIT`] characters; empty: their login.
    #[serde(default)]
    pub display: String,
    /// The git author name of their terminals (29.15); empty: the owner's.
    #[serde(default)]
    pub git_name: String,
    /// The git author e-mail of their terminals (29.15); empty: the owner's.
    #[serde(default)]
    pub git_email: String,
    pub role: ShareRole,
}

/// What a teammate may do (29.12, spike §3's role table).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareRole {
    /// Sees the shared spaces, comments; never runs anything.
    Viewer,
    /// Also types in terminals they drive, opens terminals, edits files and commits, as the
    /// owner.
    Collaborator,
}

/// Who a connection through the shared socket is (29.12): the Sharing list's person the
/// kernel's peer credentials name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guest {
    /// Their login name.
    pub name: String,
    /// Their display name ([`Person::display`], else the login).
    pub display: String,
    pub role: ShareRole,
}

/// A space Settings → Sharing may share: its id and name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceChoice {
    pub id: String,
    pub name: String,
}

/// The most people on a Sharing list.
pub const PEOPLE_LIMIT: usize = 32;
/// The longest login name, in bytes (`useradd`'s own limit).
pub const LOGIN_LIMIT: usize = 32;
/// The longest display name, in characters (spike §8).
pub const DISPLAY_LIMIT: usize = 40;

/// A Unix login name Hive takes (29.12): `^[a-z_][a-z0-9_-]{0,31}$`, the portable form
/// `useradd` accepts. Nothing else ever reaches a command line or a path: it is the owner's
/// name in `hive bridge --join <owner>`.
pub fn check_login(name: &str) -> Result<(), String> {
    let first = |c: char| c.is_ascii_lowercase() || c == '_';
    let rest = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-';
    let mut chars = name.chars();
    let valid = chars.next().is_some_and(first) && chars.all(rest);
    if name.is_empty() {
        Err("A login name must not be empty".to_owned())
    } else if name.len() > LOGIN_LIMIT {
        Err(format!("A login name is at most {LOGIN_LIMIT} characters"))
    } else if !valid {
        Err(format!(
            "The login name {name:?} may hold only a-z, 0-9, _ and -, and starts with a letter or _"
        ))
    } else {
        Ok(())
    }
}

/// The default keep time of a remote's terminals (Q3: 24 h).
pub const KEEP_MINUTES: u32 = 1440;
/// The most remote hosts in the settings.
pub const HOST_LIMIT: usize = 32;
/// The longest host alias, in bytes.
pub const HOST_ALIAS_LIMIT: usize = 255;

impl Default for RemoteSettings {
    fn default() -> Self {
        Self {
            hosts: Vec::new(),
            keep_minutes: KEEP_MINUTES,
            joined: Vec::new(),
        }
    }
}

/// A host alias `ssh` may be given (26.17): not empty, at most [`HOST_ALIAS_LIMIT`] bytes, no
/// leading `-` (it would be read as an option), and only ASCII letters, digits and `.`, `_`,
/// `@`, `:`, `%`, `[`, `]`, `-`: `ssh` puts the alias into a `ProxyCommand`, `Match exec` or
/// `LocalCommand` of `~/.ssh/config` (`%h`, `%n`) unquoted, so a shell character could run
/// there (the CVE-2023-51385 class).
pub fn check_host(alias: &str) -> Result<(), String> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || "._@:%[]-".contains(c);
    if alias.is_empty() {
        Err("A host alias must not be empty".to_owned())
    } else if alias.len() > HOST_ALIAS_LIMIT {
        Err(format!("A host alias is at most {HOST_ALIAS_LIMIT} bytes"))
    } else if alias.starts_with('-') {
        Err(format!("The host alias {alias:?} must not start with -"))
    } else if !alias.chars().all(allowed) {
        Err(format!(
            "The host alias {alias:?} may hold only letters, digits and . _ @ : % [ ] -"
        ))
    } else {
        Ok(())
    }
}

/// The gh config folders (24.13) besides `gh`'s own, whose accounts a space may pick.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GhSettings {
    /// Each a `GH_CONFIG_DIR`.
    pub config_dirs: Vec<String>,
}

/// The Claude accounts (12.2), besides the default one (no `CLAUDE_CONFIG_DIR`: `~/.claude`),
/// which always exists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClaudeSettings {
    pub accounts: Vec<Account>,
    /// The default account's name (21.4): [`DEFAULT_ACCOUNT`] when missing or empty in the file.
    pub default_name: String,
    /// Sessions are shared between the accounts (21.10, D22.5): resuming one from the history
    /// runs as the account of its project's space (22.5), its log moved into that account's folder. Off: as the
    /// account it ran as.
    pub share_sessions: bool,
    /// Every account's `CLAUDE.md` imports the user's `~/.claude/CLAUDE.md` (33.22): the
    /// service makes `<account>/CLAUDE.md` with the line `@~/.claude/CLAUDE.md` where there is
    /// none, when it makes an account's folder, at its start and when this is turned on. Off,
    /// nothing is written; the accounts' state is still shown. On by default.
    pub share_instructions: bool,
}

/// The default Claude account's name unless renamed (12.2, 21.4).
pub const DEFAULT_ACCOUNT: &str = "Default";

impl Default for ClaudeSettings {
    fn default() -> Self {
        Self {
            accounts: Vec::new(),
            default_name: DEFAULT_ACCOUNT.to_owned(),
            share_sessions: false,
            share_instructions: true,
        }
    }
}

/// A Claude account: a name and its `CLAUDE_CONFIG_DIR`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub name: String,
    pub config_dir: String,
    /// Hive made its folder (22.3, D22.1): one in Hive's `accounts/`, which removing the account
    /// may delete. Set by the service from `config_dir`, never taken from the file or the app.
    #[serde(default)]
    pub hive_folder: bool,
}

/// Whether a Claude account reads the user's `~/.claude/CLAUDE.md` (33.22): with
/// `CLAUDE_CONFIG_DIR` set, Claude Code reads the account's own `CLAUDE.md` instead, which must
/// import it (`@~/.claude/CLAUDE.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountInstructions {
    pub config_dir: String,
    pub state: InstructionsState,
    /// Why its `CLAUDE.md` could not be read, or the import could not be added.
    pub error: Option<String>,
}

/// What an account's `CLAUDE.md` is (33.22).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstructionsState {
    /// It has a line that imports the user's `CLAUDE.md`: `@~/.claude/CLAUDE.md`, or `@` and
    /// another path naming it (spaces around it aside); or it is that file (a link to it, or a
    /// hard link).
    Imported,
    /// The account's folder has no `CLAUDE.md`.
    Missing,
    /// Its `CLAUDE.md` does not import it: `import_instructions` adds the line at its top.
    Without,
    /// Its `CLAUDE.md` is a link, and the file it leads to does not import it: Hive never
    /// writes through a link.
    Link,
    /// Its `CLAUDE.md` is no regular file, is too large, or could not be read; or its folder is
    /// gone, or no account has it (`error` says which).
    Unreadable,
}

/// Whether the Claude account whose folder is `config_dir` (`None`: the default account) has
/// logged in (21.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaudeLogin {
    pub config_dir: Option<String>,
    /// The account's name in the service's settings (27.11): the default account's as
    /// configured (21.4).
    #[serde(default)]
    pub name: String,
    pub logged_in: bool,
}

/// Which Claude account a terminal gets: `config_dir` `None` is the default account.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AccountDir {
    pub config_dir: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalSettings {
    /// A CSS font family list; `None`: the theme's (`fonts.terminal`, 30.5 Q4).
    pub font_family: Option<String>,
    /// Pixels, 8 to 32; `None`: the theme's.
    pub font_size: Option<u32>,
    /// Lines of history each new terminal keeps, 1000 to 100000.
    pub scrollback: u32,
    pub cursor_style: CursorStyle,
    pub cursor_blink: bool,
    pub copy_on_select: bool,
    /// macOS: which Option keys send Meta (Esc + key) instead of typing accents (17.14, D20.1).
    pub option_as_meta: OptionAsMeta,
    /// xterm's screen reader mode, for VoiceOver (18.37).
    pub screen_reader: bool,
    /// The shell of new terminals when the service runs natively on Windows (12.5.3);
    /// ignored elsewhere.
    pub shell: TerminalShell,
}

impl Default for TerminalSettings {
    fn default() -> Self {
        Self {
            font_family: None,
            font_size: None,
            scrollback: 5000,
            cursor_style: CursorStyle::Block,
            cursor_blink: false,
            copy_on_select: false,
            option_as_meta: OptionAsMeta::Off,
            screen_reader: false,
            shell: TerminalShell::Default,
        }
    }
}

/// Which Option keys are Meta on macOS (D20.1). A pre-20.2 file's `true` reads as `both` and
/// `false` as `off`; any other value is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", from = "OptionAsMetaFile")]
pub enum OptionAsMeta {
    #[default]
    Off,
    Left,
    Right,
    Both,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OptionAsMetaFile {
    Old(bool),
    Side(OptionAsMetaSide),
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum OptionAsMetaSide {
    Off,
    Left,
    Right,
    Both,
}

impl From<OptionAsMetaFile> for OptionAsMeta {
    fn from(file: OptionAsMetaFile) -> Self {
        match file {
            OptionAsMetaFile::Old(true) | OptionAsMetaFile::Side(OptionAsMetaSide::Both) => {
                Self::Both
            }
            OptionAsMetaFile::Old(false) | OptionAsMetaFile::Side(OptionAsMetaSide::Off) => {
                Self::Off
            }
            OptionAsMetaFile::Side(OptionAsMetaSide::Left) => Self::Left,
            OptionAsMetaFile::Side(OptionAsMetaSide::Right) => Self::Right,
        }
    }
}

/// A native Windows terminal's shell (12.5.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalShell {
    /// PowerShell: `pwsh` when it is on `PATH`, else Windows PowerShell.
    #[default]
    Default,
    Cmd,
    /// Git for Windows' `bash --login -i`.
    GitBash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorStyle {
    #[default]
    Block,
    Bar,
    Underline,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    /// A theme's id (a built-in, e.g. `one-dark`, or a file of `~/.hive/themes`, 30.5), or
    /// `system`: follows the system's dark or light appearance, live (D18.10 b), showing
    /// `dark_theme` or `light_theme`. A theme that is gone shows its fallback; the setting stays.
    pub theme: String,
    /// The theme shown with `system` while the system is dark.
    pub dark_theme: String,
    /// The theme shown with `system` while the system is light.
    pub light_theme: String,
    /// The colours of added and removed lines in the diff view, the editor's gutter markers and
    /// the Changes and Diff panel (28.6).
    pub diff_colors: DiffColors,
}

/// The diff's colours (28.6): green and red, or blue and orange for colour-blind eyes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiffColors {
    #[default]
    Standard,
    ColorBlind,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            theme: theme::ONE_DARK.into(),
            dark_theme: theme::ONE_DARK.into(),
            light_theme: theme::ONE_LIGHT.into(),
            diff_colors: DiffColors::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationSettings {
    /// The alert tone's volume in percent, 0 (mute) to 100.
    pub volume: u32,
    /// Bounce the Dock icon once when an agent needs an action while Hive is not focused (17.16).
    pub bounce: bool,
    /// Show the menu bar icon with the agents' most urgent state and the pending ones (17.22).
    pub menu_bar: bool,
    /// A shell command that ran at least this many seconds notifies when it ends (17.25),
    /// 0 (never) to 3600.
    pub command_secs: u32,
    /// Once Hive's window has been without the focus this many minutes, its return offers a
    /// summary of what happened (36.13), 0 (never) to 240.
    pub away_minutes: u32,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            volume: 100,
            bounce: true,
            menu_bar: true,
            command_secs: 10,
            away_minutes: 10,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentSettings {
    /// Seconds without terminal output after which a working agent waits for you, 2 to 60.
    pub silence_secs: u32,
    /// Minutes in the same command after which an agent looks stuck (37.6), 5 to 240.
    pub long_command_mins: u32,
    /// Closing the app asks first while agents run.
    pub confirm_close: bool,
    /// The service keeps the computer from sleeping while idle as long as an agent works or
    /// has subagents at work (17.17; macOS only).
    pub keep_awake: bool,
    /// Claude's Ctrl+G opens the prompt in Hive (38.11), not in the user's own editor.
    pub prompt_in_hive: bool,
    /// The user's own alert rules (37.9); none by default.
    pub alert_rules: AlertRules,
}

/// The settings' `agents.alert_rules` (37.9): a list of rules, each `{name, on, when, tone,
/// notify}` and what its `when` needs: `pattern` (`file`), `text` (`command`), `percent`
/// (`context`), `count` (`failures`), nothing (`stuck`). Kept as any JSON value, so a rule written
/// wrong by hand never makes the settings file invalid: `Settings.problems` lists it, and it stays
/// in the file as written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AlertRules(pub serde_json::Value);

impl Default for AlertRules {
    fn default() -> Self {
        Self(serde_json::Value::Array(Vec::new()))
    }
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self {
            silence_secs: 5,
            long_command_mins: 20,
            confirm_close: true,
            keep_awake: true,
            prompt_in_hive: true,
            alert_rules: AlertRules::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WorktreeSettings {
    /// The branch new worktrees start from; `None`: the project's current branch.
    pub default_base: Option<String>,
}

/// One project's settings.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectSettings {
    pub scripts: ProjectScripts,
    /// Whether its language servers may run (30.2a, Q4: they run its build tools): the one
    /// answer for every language given before 38.21d. `Some(false)` wins over everything.
    pub code: Option<bool>,
    /// The answer for each language, by its id (38.21d): `true` or `false`, or
    /// [`Self::BEFORE`]. Anything else (a newer Hive's) is no answer, and is kept as it was
    /// written.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub code_languages: BTreeMap<String, serde_json::Value>,
}

impl ProjectSettings {
    /// In `code_languages`: what [`Self::code`] `true` said of the language, once another one
    /// was refused.
    pub const BEFORE: &str = "before";

    /// Whether the user allowed `language`'s server here; `None` when never asked. The answer
    /// for every language given before 38.21d counts only as a refusal: what an old "allowed"
    /// covers is `hive::code`'s to say.
    pub fn answer(&self, language: &str) -> Option<bool> {
        match self.code {
            Some(false) => Some(false),
            _ => self.code_languages.get(language)?.as_bool(),
        }
    }

    /// Whether the one "allowed" for every language given before 38.21d is still what stands
    /// for `language`, with no answer of its own.
    pub fn before(&self, language: &str) -> bool {
        let kept = self.code_languages.get(language);
        self.answer(language).is_none()
            && (self.code == Some(true) || kept.is_some_and(|kept| *kept == Self::BEFORE))
    }
}

/// The user's scripts for a project's worktrees. They live only in the settings, never in the
/// repository, so a cloned repository cannot run code on its own.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectScripts {
    /// Typed into a new terminal in each worktree the app creates.
    pub setup: Option<String>,
    /// Typed into a new terminal when the user runs one.
    pub run: Vec<RunScript>,
    /// Run by the service (`sh -c`, on native Windows the terminals' shell; in the worktree)
    /// before removing a worktree.
    pub archive: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunScript {
    pub name: String,
    pub command: String,
}

/// A script of a worktree (23.4): `command` is what Hive types into a new terminal there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Script {
    pub name: String,
    pub command: String,
    pub source: ScriptSource,
}

/// Where a [`Script`] comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScriptSource {
    /// The project's run scripts in Hive's settings.
    Settings,
    /// `package.json`'s `scripts`, run with the package manager its lockfile names.
    PackageJson,
    /// The tasks of `Taskfile.yml` (or `.yaml`), run with `task`.
    Taskfile,
    /// The Makefile's targets, run with `make`.
    Makefile,
}

/// A group of projects (6.14) with an optional identity for the terminals opened in them (the
/// Claude account is not the space's, 12.2: [`ClaudeSettings`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Space {
    pub id: String,
    pub name: String,
    /// Ids of its projects, in the order they were added. A project is in one space only.
    #[serde(default)]
    pub projects: Vec<String>,
    /// Which of `projects` are groups (14.1); a group's repositories are not in `projects`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
    #[serde(default)]
    pub env: SpaceEnv,
}

/// What a space's terminals get in their environment; `None` leaves the user's own.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SpaceEnv {
    /// `GIT_AUTHOR_NAME` and `GIT_COMMITTER_NAME`.
    pub git_name: Option<String>,
    /// `GIT_AUTHOR_EMAIL` and `GIT_COMMITTER_EMAIL`.
    pub git_email: Option<String>,
    /// The `gh` account whose token its terminals and Hive's own `gh` calls get as `GH_TOKEN`
    /// (with `GH_HOST`), and its folder as `GH_CONFIG_DIR` (24.13); `None`: `gh`'s active
    /// account.
    pub gh_account: Option<SpaceGhAccount>,
    /// `CLAUDE_CONFIG_DIR` (22.5, D22.15): the folder of one of the settings' Claude accounts.
    /// `None`, or a folder no account has: the default account.
    pub claude_account: Option<String>,
}

/// A `gh` login on a host, e.g. `lucasreali` on `github.com`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GhAccount {
    pub host: String,
    pub login: String,
}

/// A space's `gh` account (24.13): a login, and the gh config folder it is logged in to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceGhAccount {
    #[serde(flatten)]
    pub account: GhAccount,
    /// `GH_CONFIG_DIR`: one of the settings' gh config folders (`gh.config_dirs`); `None`:
    /// `gh`'s own config.
    #[serde(default)]
    pub config_dir: Option<String>,
}

/// A project's GitHub repository (9.31).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRepo {
    /// `owner/name`.
    pub name: String,
    pub url: String,
    /// The merge methods the repository allows, and the one GitHub offers first.
    pub merge_methods: Vec<MergeMethod>,
    pub default_merge: Option<MergeMethod>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PullState {
    Open,
    Draft,
    Merged,
    Closed,
}

/// What the reviews decided, when the repository asks for reviews.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewDecision {
    Approved,
    ChangesRequested,
    ReviewRequired,
}

/// A check's state, or all of a commit's together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    Passing,
    Failing,
    Running,
    /// Skipped, neutral or stale: neither passing nor failing.
    Skipped,
}

/// A pull request as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullSummary {
    pub number: u64,
    pub title: String,
    /// Its page on GitHub (`https://` only; empty otherwise).
    pub url: String,
    pub state: PullState,
    /// Its head branch and the branch it goes into.
    pub branch: String,
    pub base: String,
    pub author: String,
    pub review: Option<ReviewDecision>,
    /// All the checks of its last commit together; none when it has none.
    pub checks: Option<CheckState>,
    /// ISO 8601, as GitHub gives it.
    pub updated_at: String,
    /// The id of the project's worktree on its branch (same repository only), if any.
    pub worktree: Option<String>,
    /// Its branch is in another repository, a fork: no worktree is looked for (38.10).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fork: bool,
}

/// A pull request's details.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullDetail {
    pub summary: PullSummary,
    /// Its description (Markdown, untrusted), cut at 64 KiB.
    pub body: String,
    /// The head commit, for `PullAction::Merge`.
    pub head: String,
    pub additions: u64,
    pub deletions: u64,
    /// GitHub found conflicts with the base.
    pub conflicts: bool,
    /// Reviews and comments, oldest first (hidden comments left out), at most 50.
    pub notes: Vec<PullNote>,
    pub checks: Vec<PullCheck>,
    pub files: Vec<PullFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullNote {
    pub author: String,
    /// Markdown, untrusted, cut at 16 KiB.
    pub body: String,
    /// ISO 8601.
    pub at: String,
    /// A review's verdict; none for a comment.
    pub review: Option<ReviewState>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewState {
    Approved,
    ChangesRequested,
    Commented,
    Dismissed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullCheck {
    pub name: String,
    pub workflow: Option<String>,
    pub state: CheckState,
    /// Its page (`https://` only).
    pub url: Option<String>,
    /// The Actions run it belongs to, when its page is one (9.32's run view).
    pub run: Option<u64>,
}

/// A pull request's review thread (38.10): comments on lines of a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullThread {
    /// GitHub's id, to tell it from the others.
    pub id: String,
    pub path: String,
    /// The lines it is on (1-based, both ends in it): where they were when it is outdated. None
    /// for a thread on the whole file.
    pub lines: Option<ThreadLines>,
    pub resolved: bool,
    /// The code it is on changed since.
    pub outdated: bool,
    /// Its page on GitHub (`https://` only).
    pub url: Option<String>,
    /// Oldest first (hidden comments left out), at most 20.
    pub comments: Vec<ThreadComment>,
    /// How many later comments are not here.
    pub more: u64,
}

/// The lines a review thread is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadLines {
    pub from: u64,
    pub to: u64,
    /// Counted in the file before the pull request's changes (a comment on removed lines).
    pub old: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadComment {
    /// GitHub's, one to a comment.
    pub id: String,
    pub author: String,
    /// Markdown, untrusted, cut at 16 KiB.
    pub body: String,
    /// ISO 8601.
    pub at: String,
}

/// What `QuoteForAgent` quotes (38.10): someone else's words, as the service sent them to the
/// app or as the app has them, and what they are. All of it is untrusted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Quote {
    /// A failed job of the workflow run `run` (its number within `workflow`) and the end of its
    /// log, as `JobLog` gave it.
    JobLog {
        job: String,
        workflow: String,
        run: u64,
        /// The run's branch and what started it: a fork's branch may have the name of one of the
        /// repository's, and GitHub's answer does not say whose it is.
        branch: String,
        event: String,
        url: String,
        log: String,
    },
    /// A review thread of the pull request `pull`.
    ReviewThread { pull: u64, thread: PullThread },
    /// What a command run in a terminal printed (38.12), as its screen shows it. `command` and
    /// `exit` as its shell told them, if it did.
    CommandOutput {
        command: Option<String>,
        exit: Option<i32>,
        output: String,
        /// The beginning of `output` is not there: the terminal no longer had it, or it was too
        /// long to send.
        cut: bool,
    },
    /// An element of `worktree`'s previewed page (38.14), and the user's own `note` on it.
    Element {
        worktree: String,
        picked: element::Picked,
        note: String,
    },
}

/// A workflow run as the Actions view lists it (9.32).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSummary {
    /// GitHub's id (`databaseId`), for `OpenRun` and `ActOnRun`.
    pub id: u64,
    /// Its number within its workflow.
    pub number: u64,
    pub workflow: String,
    /// What GitHub shows as its title (the commit message, the pull request's title…).
    pub title: String,
    pub branch: String,
    /// What started it (`push`, `pull_request`, `schedule`…).
    pub event: String,
    pub state: CheckState,
    /// GitHub's conclusion once completed, else its status: lowercase letters and `_`
    /// (`success`, `failure`, `cancelled`, `in_progress`, `queued`…).
    pub status: String,
    /// Its page (`https://` only; empty otherwise).
    pub url: String,
    /// ISO 8601, as GitHub gives them.
    pub created_at: String,
    pub started_at: String,
    pub updated_at: String,
    /// The id of the project's worktree on its branch, if any.
    pub worktree: Option<String>,
}

/// A run's jobs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunDetail {
    pub summary: RunSummary,
    pub jobs: Vec<RunJob>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunJob {
    /// GitHub's id, for `OpenJobLog`.
    pub id: u64,
    pub name: String,
    pub state: CheckState,
    /// As in [`RunSummary`].
    pub status: String,
    pub url: String,
    /// ISO 8601; GitHub's zero time (year 1) until it happened.
    pub started_at: String,
    pub completed_at: String,
    pub steps: Vec<RunStep>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunStep {
    pub number: u64,
    pub name: String,
    pub state: CheckState,
    /// As in [`RunSummary`].
    pub status: String,
}

/// What the app's "Create pull request" dialog gives its own command (9.31; `push`, 27.6),
/// which sends it as `CreatePull`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullForm {
    pub title: String,
    pub body: String,
    pub base: String,
    pub draft: bool,
    /// The confirmed remote and ref to push to first (27.6); none: no push.
    #[serde(default)]
    pub push: Option<PushAt>,
}

/// What the app's Sessions give its own `resume_session` command (32.8q), which sends it as
/// `ResumeSession`: that message's fields, and the folder its tab shows the terminal in (the
/// session's `cwd`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resume {
    pub id: String,
    pub fork: bool,
    #[serde(default)]
    pub account: Option<AccountDir>,
    /// Only typed, never sent: the user presses Enter (38.13).
    #[serde(default)]
    pub typed: bool,
    pub cwd: String,
    pub cols: u16,
    pub rows: u16,
}

/// Where a push goes (27.6): the remote (a name, or a URL as `branch.<name>.remote` may be)
/// and its ref (`refs/heads/<name>`), compared exactly, never as the shown `remote/name`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushAt {
    pub remote: String,
    pub merge: String,
}

/// Which git action of the Changes panel (27.6) a `GitDone` or `GitFailed` answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitAction {
    Stage,
    Unstage,
    Commit,
    Push,
}

/// What an `ApplyHunk` (37.15) does with a hunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HunkAction {
    /// Into the index, as `git add` would store it.
    Stage,
    /// Out of the index, back to what `HEAD` has there.
    Unstage,
    /// Off the disk, back to what the index has there; what was there is kept first.
    Discard,
}

/// What to do with one hunk, as an `ApplyHunk` asks it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HunkAsk {
    pub action: HunkAction,
    pub id: u32,
    /// The `version` and `index` of the `FileHunks` that told the hunk.
    pub version: Option<String>,
    pub index: String,
}

/// One change of a file (37.15): unstaged, between the index and the disk, or staged, between
/// `HEAD` and the index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hunk {
    /// Its name in this `FileHunks`.
    pub id: u32,
    /// The line on disk (1-based) it starts at; for one that only removes lines, the line they
    /// were before, one past the last at the file's end.
    pub line: u32,
    /// Its lines added and removed.
    pub added: u32,
    pub removed: u32,
    pub staged: bool,
    /// The whole file: a new or a deleted one.
    pub whole: bool,
    /// Too much changed to tell the changes apart: all from the first one to the last, with the
    /// unchanged lines between. It is not discarded.
    pub coarse: bool,
}

/// A changed file's part in the index (27.6): what the next commit takes of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Staged {
    No,
    /// Some of its changes.
    Partly,
    Yes,
}

/// A workflow that can be run by hand (`workflow_dispatch`, 27.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workflow {
    /// Its file name in `.github/workflows`, e.g. `ci.yml`.
    pub file: String,
    /// Its `name`, else its file name.
    pub name: String,
    pub inputs: Vec<WorkflowInput>,
}

/// An input of a workflow's `workflow_dispatch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowInput {
    pub name: String,
    pub description: String,
    pub required: bool,
    pub default: Option<String>,
    /// `string`, `boolean`, `choice`, `number` or `environment`.
    pub kind: String,
    /// A `choice`'s options.
    pub options: Vec<String>,
}

/// An input's value for `RunWorkflow`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowValue {
    pub name: String,
    pub value: String,
}

/// What `ActOnRun` does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RunAction {
    /// Runs it again: every job, or only the failed ones.
    Rerun {
        failed: bool,
    },
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullFile {
    pub path: String,
    pub additions: u64,
    pub deletions: u64,
}

/// What `ActOnPull` does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PullAction {
    /// Draft → ready for review.
    Ready,
    Close,
    /// Only while `head` is still its head commit (the one the human saw).
    Merge {
        method: MergeMethod,
        head: String,
    },
    /// Into a new worktree `pr-<number>` on the pull request's branch.
    Checkout,
}

/// An account as `gh auth status` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GhLogin {
    pub host: String,
    pub login: String,
    /// `gh`'s active account on its host.
    pub active: bool,
    /// Its token works (`gh` checked it); false when `gh` failed to log in with it.
    pub logged_in: bool,
}

/// A git repository inside WSL that the app follows (#4), or a group: a folder holding
/// repositories (14.1), or a folder project: a folder in no repository, holding none (23.1).
/// Paths are the service's, never derived by the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    /// Stable id: the repository's top-level path (the group's folder).
    pub id: String,
    pub name: String,
    pub path: String,
    /// Every worktree from `git worktree list` (#8), the main one first. A group has one, its
    /// folder (never a git worktree): where its own terminals and agents are placed.
    pub worktrees: Vec<Worktree>,
    /// Why the worktrees could not be listed (e.g. the folder was moved).
    pub error: Option<String>,
    /// A group (14.1): a folder that is not a repository, whose repositories are the
    /// projects with it as `parent`. Optional, so adding it kept protocol 1 compatible.
    #[serde(default)]
    pub group: bool,
    /// A folder project (23.1): a group (`group` is true too) whose folder holds no
    /// repository. Its folder has a files panel, but no changes, pull requests, runs or new
    /// worktree; "Initialize git" (`InitGit`) makes it a repository.
    #[serde(default)]
    pub folder: bool,
    /// The group holding this project; `None` for one followed on its own.
    #[serde(default)]
    pub parent: Option<String>,
    /// A colocated Jujutsu repository (28.26): a `.jj` folder sits beside the main worktree's
    /// `.git`. The Changes panel warns next to the main worktree's Stage/Commit. Optional, so
    /// adding it kept protocol 1 compatible.
    #[serde(default)]
    pub jj: bool,
    /// In a [`jj`](Project::jj) repository whose main worktree is detached (jj keeps it so),
    /// the branch the other worktrees are compared with instead of the main worktree's: the
    /// first of `main`, `master`, `trunk` under `refs/heads/` (28.26). Optional, as `jj`.
    #[serde(default)]
    pub trunk: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worktree {
    /// Stable id: the worktree's path.
    pub id: String,
    /// Shown in the sidebar: the folder name for a Claude worktree, else the branch.
    pub name: String,
    pub path: String,
    /// `None` when detached.
    pub branch: Option<String>,
    /// The repository's main worktree.
    pub main: bool,
    /// Follows Claude's convention: `<repo>/.claude/worktrees/<name>` (#7).
    pub claude: bool,
    /// `None` when git could not tell.
    pub status: Option<WorktreeStatus>,
    /// The worktree (its path) this one reviews (27.4): the sidebar shows it under that one.
    /// Optional, so adding it kept protocol 1 compatible.
    #[serde(default)]
    pub review_of: Option<String>,
}

/// The most days a `get_usage_history` asks for.
pub const USAGE_DAYS: usize = 90;
/// The most worktrees a `usage_history` lists, all its projects' together.
pub const USAGE_WORKTREES: usize = 1000;
/// The most models a `usage_history` lists of a project or a worktree, the ones of no name
/// included.
pub const USAGE_MODELS: usize = 9;

/// Tokens, as the API counts them (37.10).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageTokens {
    /// Read without the prompt cache.
    pub input: u64,
    pub output: u64,
    /// Read from the prompt cache.
    pub cache_read: u64,
    /// Written to the prompt cache.
    pub cache_written: u64,
}

/// A day of a `usage_history`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageDay {
    /// When it begins, as asked.
    pub from_ms: u64,
    pub tokens: UsageTokens,
}

/// A model's part of a project's or a worktree's tokens; `None`: the models its log does not
/// name, and those past the most listed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageModel {
    pub model: Option<String>,
    pub tokens: UsageTokens,
}

/// A project of a `usage_history`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageProject {
    pub id: String,
    pub name: String,
    pub tokens: UsageTokens,
    /// The most first.
    pub models: Vec<UsageModel>,
    /// The most first.
    pub worktrees: Vec<UsageWorktree>,
    /// The worktrees past the most listed.
    pub others: Option<UsageOthers>,
}

/// A worktree of a [`UsageProject`]; `removed`: it is gone, its tokens stay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageWorktree {
    pub path: String,
    pub name: String,
    pub removed: bool,
    pub tokens: UsageTokens,
    /// The most first.
    pub models: Vec<UsageModel>,
}

/// The worktrees of a project not listed one by one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageOthers {
    pub count: u32,
    pub tokens: UsageTokens,
}

/// How far a count of the logs is, in bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageCounting {
    pub done: u64,
    pub total: u64,
}

/// What "Bring changes back" of a review (27.4) would do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewPlan {
    /// The reviewed worktree (its path), its branch the commits go to and that branch's commit:
    /// `BringBack` must still find both.
    pub reviewed: String,
    pub into: String,
    pub base: String,
    /// The review's branch, and its tip: the commit id `BringBack` must still find there.
    pub branch: String,
    pub tip: String,
    /// The commits that would go, newest first, at most [`BRING_BACK_SHOWN`]; `total` counts
    /// them all.
    pub commits: Vec<ReviewCommit>,
    pub total: u64,
    /// The reviewed branch has no commit of its own since: it moves to `tip`, no merge commit.
    pub fast_forward: bool,
}

/// Most commits a [`ReviewPlan`] lists.
pub const BRING_BACK_SHOWN: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewCommit {
    pub id: String,
    /// Its subject line, cut by the service.
    pub summary: String,
}

/// A worktree's health, for the sidebar. Hive never merges anything (#12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeStatus {
    /// Files that differ from `HEAD`, untracked ones included, as `changes` lists them.
    pub changes: u64,
    /// Their lines added and removed against `HEAD`, as `changes` totals them (a binary file
    /// adds none). Optional, so adding them kept protocol 1 compatible.
    #[serde(default)]
    pub added: u64,
    #[serde(default)]
    pub removed: u64,
    /// Commits of its `HEAD` missing from the branch checked out in the main worktree, and
    /// the reverse; `None` for the main worktree itself, or when that one is detached.
    pub ahead: Option<u64>,
    pub behind: Option<u64>,
    /// Every commit of its `HEAD` is on the main worktree's branch.
    pub merged: bool,
    /// When its `HEAD` was committed, in milliseconds since the Unix epoch.
    pub last_commit_ms: u64,
}

/// What merging a worktree with the others of its repository would conflict with (37.11). Hive
/// never merges anything (#12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeConflicts {
    /// The worktree's path.
    pub path: String,
    /// The main branch first, then the other worktrees in their project's order.
    pub with: Vec<ConflictWith>,
    /// The files it and another both changed that are too large to compare: they may conflict, and
    /// are not to be told as if they did. Omitted when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub large: Vec<ConflictWith>,
    /// The others it was not compared with, by reason: never to be shown as free of conflicts.
    /// Omitted when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unchecked: Vec<Unchecked>,
}

/// How many worktrees one was not compared with, and why ([`WorktreeConflicts`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unchecked {
    pub why: NotCompared,
    pub others: u64,
}

/// Why two worktrees were not compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotCompared {
    /// The host's git is older than 2.38, whose merges need a worktree.
    Git,
    /// What they changed is too large, or needs too much memory of git's.
    Size,
    /// Too many files, commits or worktrees.
    Many,
    /// Their histories cross: there is no one commit they left each other at.
    History,
    /// Git failed, or took too long.
    Failed,
    /// Their turn has not come yet, or not since one of them changed.
    Waiting,
}

/// One side of a [`WorktreeConflicts`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictWith {
    /// The other worktree's path; `None` for a main branch no worktree is on (a jj trunk).
    pub worktree: Option<String>,
    /// The other worktree's name, or the main branch's.
    pub name: String,
    /// The files that would conflict, sorted, as `changes` names files; may be empty (a
    /// conflict about a folder's rename names no file).
    pub files: Vec<String>,
    /// How many more there are than `files` lists. Omitted when none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub more: u64,
    /// Those of `files` that this worktree does not have: git names a file as the merge would,
    /// where the other renamed it. Omitted when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub absent: Vec<String>,
    /// One of the two changed since: they are to be compared again. Omitted when not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub old: bool,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// A Claude Code session of a followed project, from its log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// Its session id (the log's name).
    pub id: String,
    /// The followed project and worktree its working directory lies in.
    pub project: String,
    pub worktree: String,
    pub cwd: String,
    /// A title set by the user or Claude, else the first prompt; cut at the service's cap.
    pub title: Option<String>,
    /// Who wrote the last message with text, and its text (cut).
    pub last_role: Option<SessionRole>,
    pub last_text: Option<String>,
    /// User and assistant messages with text.
    pub messages: u64,
    pub model: Option<String>,
    pub branch: Option<String>,
    /// The last turn's context (input with cache writes and reads) and the output so far.
    pub context_tokens: u64,
    pub output_tokens: u64,
    /// When its log last changed, in milliseconds since the Unix epoch.
    pub updated_ms: u64,
    /// The log's path.
    pub log: String,
    /// Its state by how the log ends (a session running in a Hive terminal has its live one).
    pub state: AgentState,
    /// A `claude` is known to run it: in a Hive terminal (its hooks name it), or
    /// outside Hive (Claude's record of the process, its `--resume`/`--session-id`, or its
    /// open log name it).
    pub running: bool,
    /// The Claude config folder its log is in (the account it ran as, 12.2); `None`: the
    /// default account's.
    pub config_dir: Option<String>,
    /// What to type in a terminal to go on with it, in its folder and as its account, for the
    /// shell Hive's terminals run; `None` when that shell (Command Prompt) cannot quote its
    /// folders.
    #[serde(default)]
    pub resume_command: Option<String>,
    /// The files Hive recorded it changing (27.5), 0 when none.
    #[serde(default)]
    pub files_changed: u64,
}

/// What the `memory` of a process is in `Resources` (37.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind {
    /// macOS's physical footprint, as Activity Monitor shows it.
    Footprint,
    /// Linux's resident memory: what processes share is counted in each of them.
    Resident,
}

/// One process in `Resources` (37.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessUse {
    pub pid: u32,
    /// When it started, in the system's own unit: with `pid`, it names one process.
    pub started: u64,
    /// Its program, and the script an interpreter runs ("node vite"); never its arguments.
    pub name: String,
    /// The CPU it used since the last `Resources`, in thousandths of one core (a process on
    /// several cores passes 1000); `None` until it was read twice.
    pub cpu: Option<u32>,
    /// In bytes, as `Resources.memory` says.
    pub memory: u64,
}

/// An open terminal in `Resources` (37.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalUse {
    /// Its `HIVE_TERMINAL_ID`.
    pub id: u32,
    pub cwd: String,
    /// The worktree it opened in.
    pub worktree: Option<String>,
    /// The name of the teammate who opened it; `None` for the owner's own.
    pub opener: Option<String>,
    pub agent: Option<TerminalAgent>,
    /// The sums of all its processes, `more` too.
    pub cpu: Option<u32>,
    pub memory: u64,
    /// The busiest first, at most the service's cap.
    pub processes: Vec<ProcessUse>,
    /// How many more it has.
    pub more: u32,
}

/// The agent of a terminal in `Resources` (37.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalAgent {
    pub id: String,
    pub title: Option<String>,
}

/// A process that a closed terminal left behind (37.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftProcess {
    #[serde(flatten)]
    pub process: ProcessUse,
    /// The folder it runs in, and the followed worktree holding it.
    pub cwd: Option<String>,
    pub worktree: Option<String>,
    /// The names of the first processes it started, or that those started: they may stop with it.
    pub below: Vec<String>,
    /// How many more there are.
    pub below_more: u32,
}

/// The files a session's last turn changed (36.12): the first of them by path, and how many in all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnFiles {
    /// Relative to the session's worktree, at most the service's cap.
    pub paths: Vec<String>,
    pub total: u64,
}

/// A turn whose snapshot is kept (37.13): what [`DiffBase::PastTurn`] compares with and
/// [`RestoreFrom::Turn`] restores.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PastTurn {
    pub session: String,
    /// The turn's number in its session.
    pub n: u64,
    /// The agent's title, or the start of its session id.
    pub title: String,
    /// The first line of its prompt, cleaned and cut at the service's cap; `None` when it was
    /// not told.
    pub prompt: Option<String>,
    pub started_ms: u64,
    /// As [`TurnBase::late`].
    pub late: bool,
    /// The files changed in the worktree between its start and the next turn's (now, for the
    /// latest); `None` when that cannot be told.
    pub files: Option<TurnFiles>,
}

/// The files one restore replaced, kept so it can be undone (37.13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedFiles {
    pub id: u64,
    pub made_ms: u64,
    /// It was the undo of another restore.
    pub undo: bool,
    pub files: TurnFiles,
}

/// What a restore puts a worktree's files back to (37.13).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestoreFrom {
    /// As they were when turn `n` of `session` started; its last turn without `n`.
    Turn { session: String, n: Option<u64> },
    /// As they were before the restore that saved them.
    Save { id: u64 },
}

/// What a restore does to a file (37.13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestoreChange {
    /// It is there, and gets its older content.
    Write,
    /// It was not there then: deleted.
    Delete,
    /// It is not there now: brought back.
    BringBack,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreFile {
    /// Relative to the worktree.
    pub path: String,
    pub change: RestoreChange,
}

/// A file a restore leaves as it is, though it is not as it was then, and why (37.13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptFile {
    pub path: String,
    pub why: String,
}

/// Why an archive is refused, when the user may go past it once told (38.13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveRisk {
    /// A process works in the worktree.
    Running,
    /// The project's archive script failed.
    Script,
}

/// An archived worktree (38.13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Archive {
    pub id: u64,
    /// Its project's id (its main worktree's path), followed or not.
    pub project: String,
    /// Where it was, and that folder's name.
    pub path: String,
    pub name: String,
    /// `None`: it was on no branch.
    pub branch: Option<String>,
    /// The name of its last Claude session.
    pub session: Option<String>,
    /// How many files it had uncommitted.
    pub changed: u64,
    pub archived_ms: u64,
    /// When it was last restored: the archive stays until the user deletes it.
    pub restored_ms: Option<u64>,
    /// What the archive takes on disk.
    pub bytes: u64,
}

/// What a note of the user's is on (36.12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NoteTarget {
    /// The session `id`.
    Session { id: String },
    /// The worktree of a followed project at `path`.
    Worktree { path: String },
}

/// A note of the user's (36.12): one plain line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub target: NoteTarget,
    pub text: String,
}

/// A Claude account's usage window (`rate_limits.five_hour` of Claude Code's statusline input,
/// 12.1, or `rate_limits.seven_day`, 15.3): the percentage used, rounded, and when it resets
/// (Unix epoch seconds).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionWindow {
    pub used_percentage: u8,
    pub resets_at: u64,
}

/// What Claude Code's statusline input says of its own session (36.17), in `StatuslineUsage`: a
/// report replaces the one before it, so a field left out is one the session no longer has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatuslineSession {
    /// The input's `session_id`: the agent's id.
    pub id: String,
    /// Its prompt cache; `None` before its first answer, with caching off, or from an older
    /// Claude Code.
    #[serde(default)]
    pub cache: Option<PromptCache>,
}

/// A session's prompt cache (`prompt_cache` of Claude Code's statusline input, 36.17).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptCache {
    /// When it goes cold (Unix epoch seconds); `None` when it is cold already.
    pub expires_at: Option<u64>,
    /// The tokens the next request reads again once it is cold, when known.
    pub recache_tokens: Option<u64>,
}

/// Which usage window a `UsageAlert` is about (17.23).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageWindow {
    /// The 5-hour window.
    Session,
    /// The 7-day window.
    Week,
}

/// A terminal a remote service kept running while no app was attached (26.16, `TerminalsKept`):
/// its channel, the folder it opened in, its `TerminalOpened`'s `worktree` and `account`, and
/// `offset`, the bytes of output it wrote so far.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptTerminal {
    pub channel: u32,
    pub cwd: String,
    pub worktree: Option<String>,
    pub account: String,
    pub offset: u64,
}

/// A Claude session that ran in a Hive terminal, the folder it ran in and its terminal's Claude
/// config folder (`None`: the default account, 12.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenSession {
    pub id: String,
    pub cwd: String,
    #[serde(default)]
    pub config_dir: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionRole {
    User,
    Assistant,
}

/// Which side of a file a line number counts on (27.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineSide {
    /// The file as it is in the worktree: the editor, or the diff's new side.
    Worktree,
    /// The diff's old side, the file at the diff's base.
    Base,
}

/// Lines of a file's diff that moved (37.16): on its old side (`base`) they went to another
/// place, on its new side they came from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovedBlock {
    pub side: LineSide,
    /// The first of them (1-based), and how many.
    pub line: u32,
    pub lines: u32,
    pub other: MovedEnd,
    /// Their indentation is not the same at both ends.
    pub changed: bool,
}

/// The other end of a [`MovedBlock`], on the other side of the diff of `path`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovedEnd {
    /// The changed file, by its path now.
    pub path: String,
    /// Its path at the base, when the lines were there and it was renamed since. Left out when not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    /// The first line there (1-based).
    pub line: u32,
}

/// Who wrote a line, as far as Hive recorded (27.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LineOrigin {
    /// An agent's `Edit` or `Write`. `commit`: found through `git blame`'s commit, so only
    /// probable; `None`: followed live in the file.
    Session {
        edit: Box<LineEdit>,
        commit: Option<LineCommit>,
    },
    /// The user, in Hive's editor, at `ms` (since the Unix epoch).
    Editor { ms: u64 },
    /// No session recorded for it: changed outside an agent's `Edit`/`Write`, or before Hive
    /// recorded the file. `commit`: the commit `git blame` gives, when it is committed.
    Unknown { commit: Option<LineCommit> },
}

/// The recorded edit that wrote a line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineEdit {
    /// The session id.
    pub session: String,
    /// Its name, as the sessions list shows it, when its log is found.
    pub title: Option<String>,
    /// Its log is gone (deleted in the Sessions view): the record stays.
    pub deleted: bool,
    /// The followed project and worktree its edit was in.
    pub project: Option<String>,
    pub worktree: String,
    /// The subagent that made the edit, if any.
    pub agent: Option<String>,
    pub agent_type: Option<String>,
    /// `Edit`, `Write`, `MultiEdit`.
    pub tool: String,
    pub tool_use_id: Option<String>,
    /// When it was recorded, in milliseconds since the Unix epoch.
    pub ms: u64,
    /// The user changed the edit before accepting it.
    pub user_modified: bool,
    /// The lines (1-based) around the asked one that are still from this edit; for a probable
    /// answer, the asked line.
    pub start: u32,
    pub len: u32,
}

/// A commit, as `git blame` names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineCommit {
    pub id: String,
    pub author: String,
    /// Its author time, in milliseconds since the Unix epoch.
    pub ms: u64,
    pub summary: String,
}

/// A file a session changed (27.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionFile {
    pub worktree: String,
    /// Relative to the worktree.
    pub path: String,
    /// The session's recorded edits of it.
    pub edits: u32,
    /// How many of its lines are still the session's, as Hive last looked.
    pub lines_now: u32,
    /// The first of those lines (1-based), to open the file at.
    pub first_line: Option<u32>,
    /// The last edit, in milliseconds since the Unix epoch.
    pub last_ms: u64,
}

/// What of a session to locate for Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionTarget {
    Log,
    Folder,
}

/// A subfolder listed for "Add project".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dir {
    pub name: String,
    /// Holds a `.git` entry: a repository (or a worktree) of its own.
    pub git: bool,
}

/// Most bytes one `ReadFile` answers with (24.2), well inside one frame.
pub const READ_LIMIT: u32 = 1_048_576; // 1 MiB

/// The type of an HTML page (24.4) in `Media` and `FileRange`, the one text type the viewer
/// previews; the app's scheme gives it its own CSP (`scheme::policy`).
pub const HTML_TYPE: &str = "text/html; charset=utf-8";

/// A file the viewer shows as an image or a PDF (24.2, 24.3), or previews as an HTML page
/// (24.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Media {
    /// `image/png`, `image/jpeg`, `image/gif`, `image/webp`, `image/svg+xml` or
    /// `application/pdf`, read from the file's bytes; else `text/html; charset=utf-8` for a
    /// `.html` / `.htm` file.
    pub mime: String,
    /// Names the worktree in `hive-file:` URLs and `ReadFile` (random, for the service's run).
    pub token: String,
    /// Changes with the file on disk, so a new URL loads it again.
    pub version: String,
}

/// One change to the table of a CSV or TSV text (25.4). Rows and columns count from 0, among the
/// rows the table shows (the first one, its header, is row 0).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum TableEdit {
    /// The cell takes `value`; a cell past the end of a short row makes the row longer.
    SetCell {
        row: u32,
        column: u32,
        value: String,
    },
    /// An empty row before row `at`; at the number of rows, after the last one.
    InsertRow {
        at: u32,
    },
    RemoveRow {
        at: u32,
    },
    /// An empty column before column `at`; at the number of columns, after the last one.
    InsertColumn {
        at: u32,
    },
    RemoveColumn {
        at: u32,
    },
}

/// One sheet of a table file (23.6): its first rows and how many it has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sheet {
    /// The sheet's name in a workbook; empty for a CSV or TSV file.
    pub name: String,
    /// The first rows (at most the service's cap, and what fits in one frame), each its cells
    /// as text; rows may differ in length.
    pub rows: Vec<Vec<String>>,
    /// How many rows the sheet has, counting those not sent.
    pub total: u64,
    /// The file was counted only up to the service's cap: it has more than `total` rows.
    pub partial: bool,
}

/// The largest file handed to a language server (30.2a, spike §6.3): the viewer's text limit.
pub const CODE_TEXT_LIMIT: usize = 1_048_576; // 1 MiB
/// The most changes in one `code_edit`.
pub const CODE_CHANGES: usize = 1000;
/// The most bytes of text in one `code_edit`'s changes.
pub const CODE_EDIT_TEXT: usize = 1_048_576; // 1 MiB
/// The most bytes of a server's error output kept, for `code_log`.
pub const CODE_LOG_LIMIT: usize = 65_536;
/// The most diagnostics of one file in `code_diagnostics` (30.4b, spike §6.3).
pub const CODE_DIAGNOSTICS: usize = 500;
/// The most characters of a diagnostic's message (30.4b): with [`CODE_DIAGNOSTICS`] of them,
/// even as JSON's six bytes a character, one message stays within [`MAX_PAYLOAD`].
pub const CODE_DIAGNOSTIC_TEXT: usize = 1000;
/// The most characters of a diagnostic's code (`E0308`, `reportMissingImports`).
pub const CODE_DIAGNOSTIC_CODE: usize = 100;

/// A diagnostic of an open file (30.4b): from `from` to `to` (UTF-16 offsets in the text at the
/// message's `seq`), how serious, the server's message and its code, if any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeDiagnostic {
    pub from: u32,
    pub to: u32,
    pub severity: CodeSeverity,
    pub message: String,
    pub code: Option<String>,
}

/// How serious a diagnostic is: LSP's four kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodeSeverity {
    Error,
    Warning,
    Info,
    Hint,
}
/// The most bytes of a `hover_info`'s Markdown (30.4a, spike §6.3).
pub const HOVER_LIMIT: usize = 32_768;

/// The most items in one `completions` (31.5).
pub const COMPLETION_ITEMS: usize = 200;
/// The most characters of a completion item's label (31.5), clipped.
pub const COMPLETION_LABEL: usize = 100;
/// The most characters of a completion item's detail (31.5), clipped.
pub const COMPLETION_DETAIL: usize = 200;
/// The most bytes of the text a completion item inserts, and of each of its further edits'
/// (31.5): an item past it is left out (a text cut short would be wrong code), and further
/// edits past it are all left out.
pub const COMPLETION_TEXT: usize = 4096;
/// The most further edits (an import) of one completion item (31.5): more, and none is kept.
pub const COMPLETION_EDITS: usize = 8;
/// The most bytes of a `completion_doc`'s Markdown (31.5), as a hover's.
pub const COMPLETION_DOC_LIMIT: usize = 32_768;

/// One item of a `completions` (31.5): what the popup shows (`label`, then `detail` dimmer),
/// what accepting it does to the text (`edit`, offsets of the text asked about, a snippet made
/// plain text), and its further edits of the file asked about (`edits`, an import).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompletionItem {
    pub label: String,
    pub detail: Option<String>,
    pub edit: CodeChange,
    pub edits: Vec<CodeChange>,
}

/// One edit of an open file's buffer (30.2a): the text from `from` to `to` (UTF-16 offsets in
/// the text before it) replaced by `text`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeChange {
    pub from: u32,
    pub to: u32,
    pub text: String,
}

/// The most texts of a terminal's line one `find_paths` looks up (36.19).
pub const PATHS_LIMIT: usize = 32;

/// A file a terminal's output names (36.19): its path relative to the worktree, and the line
/// (1-based) when the text gave one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalPath {
    pub path: String,
    pub line: Option<u32>,
}

/// The most occurrences in one `occurrences` (30.2b, spike §6.3's document highlights).
pub const OCCURRENCES_LIMIT: usize = 1000;

/// The most references in one `references` (30.3, spike §6.3).
pub const REFERENCES_LIMIT: usize = 2000;
/// The most definitions in one `definition` (30.3).
pub const DEFINITIONS_LIMIT: usize = 100;

/// A file's references (30.3): its path relative to the worktree, `/`-separated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReferenceFile {
    pub path: String,
    pub matches: Vec<ReferenceMatch>,
}

/// One reference (30.3, spike §8): its line (0-based) and where on it (UTF-16 units), and the
/// line's text cut at 300 characters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReferenceMatch {
    pub line: u32,
    pub character: u32,
    pub length: u32,
    pub text: String,
}

/// Where a symbol is defined (30.3, spike §8): the line (0-based) and character (UTF-16 units)
/// in `path`, relative to the worktree, or absolute when `external` (outside it, Q5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefinitionLocation {
    pub path: String,
    pub line: u32,
    pub character: u32,
    pub external: bool,
}

/// A range of an open file's text (30.4a, 30.2b): UTF-16 offsets, as [`CodeChange`]'s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeRange {
    pub from: u32,
    pub to: u32,
}

/// Who found a query's answer (30.2b): the language server, or none answers and the editor
/// finds text matches itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodeSource {
    Server,
    Text,
}

/// The most symbols one `symbols` lists (30.4c, spike §6.3).
pub const CODE_SYMBOLS: usize = 5000;

/// One symbol of a file's outline (30.4c): where its name starts, a UTF-16 offset in the
/// text asked about, and how deeply it is nested.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeSymbol {
    pub name: String,
    pub kind: SymbolKind,
    pub at: u32,
    pub depth: u32,
}

/// What a symbol is: LSP's 26 kinds folded into the few the outline shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SymbolKind {
    /// A file, module, namespace or package.
    Module,
    Class,
    Interface,
    Struct,
    Enum,
    /// An enum's member.
    Member,
    /// A function or an operator.
    Function,
    /// A method or a constructor.
    Method,
    /// A property, field or key.
    Property,
    Variable,
    /// A constant, or a literal (string, number, boolean, null).
    Constant,
    /// A type parameter.
    Type,
    /// Anything else (an array, object or event, or a kind LSP does not define).
    Other,
}

/// A worktree's language server's state, as the file's header shows it (30.2a, spike §6.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodeState {
    /// No server is known for the file's type: the features fall back to text matches.
    Unsupported,
    /// The language was never asked about in this project: `message` is the question (Q4,
    /// 38.21d), answered by `trust_project`.
    Ask,
    /// The language is not allowed in this project: nothing starts. `message` only from a
    /// remote service, whose answers no Settings shows.
    NotTrusted,
    /// The language is turned off in Settings.
    Off,
    /// No server found on the login `PATH` or in the project; no `message` once one was
    /// offered.
    Missing,
    /// No server found, and Hive can install one (`help`): offered once for each language on
    /// this Mac (38.21d).
    Offer,
    /// Hive's server is being downloaded (`progress`).
    Installing,
    /// The last install failed, for `message`.
    Failed,
    /// Hive's own server is installed, but its program is not there.
    Damaged,
    /// The server is there, a program it needs is not (`help`: the page that says how to
    /// install it).
    NeedsTool,
    /// No server found, and the user installs it with the command `help` has.
    Command,
    Starting,
    /// Started, still loading the project (`$/progress`).
    Indexing,
    Ready,
    /// Stopped for a reason (`message`): over its memory, broken output, or too many crashes.
    Stopped,
    /// Ended on its own; restarted after a while, or left stopped after the fourth time.
    Crashed,
}

/// What the buttons of a language server's line act on (38.21d).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CodeHelp {
    /// Hive's server of the plugin `plugin`, as `install_server` and `cancel_server` name it,
    /// and its download's bytes; `report`: the last one failed for what Hive's own list or the
    /// server's publisher must put right.
    Server {
        plugin: String,
        size: u64,
        report: bool,
    },
    /// How to install the program `name`: an `https` page, opened only by a click.
    Tool { name: String, url: String },
    /// A command the user runs in a terminal; Hive never does.
    Command { command: String },
    /// Nothing could limit the server, so the line asks: restarting it tries again, and its log
    /// says what went wrong.
    Unconfined,
}

/// A language Hive can install a server for (38.21d): its plugin's id, its name ("Rust") and
/// its download's bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeLanguage {
    pub plugin: String,
    pub name: String,
    pub size: u64,
}

/// A followed project, and what the user answered for each language's server there (38.21d).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeProject {
    pub id: String,
    pub name: String,
    /// Whether every language is refused at once (`projects.<id>.code` is `false`).
    pub refused: bool,
    pub languages: Vec<CodeAnswer>,
}

/// The user's answer for one language in a project: `allowed` is `None` until there is one.
/// `before`: there is none, but the project was allowed for every language before 38.21d, which
/// still covers a server of the user's own, never the copy Hive installs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeAnswer {
    pub language: String,
    pub name: String,
    pub allowed: Option<bool>,
    pub before: bool,
    /// Whether, while it is not answered, Hive's own copy of the server runs with no question,
    /// limited to reading the project (38.21c).
    #[serde(default)]
    pub limited: bool,
}

/// A language server Settings shows (30.2a): where it was found, if it was, and its version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeServerInfo {
    /// The language's id (`rust`, `typescript`, …), as `code.off` names it.
    pub language: String,
    /// The language's name ("Rust").
    pub name: String,
    /// The server's program ("rust-analyzer").
    pub program: String,
    /// Where it was found; `None` when it was not (or it is looked for in each project).
    pub path: Option<String>,
    /// What `--version` printed, its first line.
    pub version: Option<String>,
    /// Where else it is looked for ("each project's node_modules"), or why it was not found.
    pub note: Option<String>,
}

/// Code intelligence's settings (30.2a, spike §6.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CodeSettings {
    /// The most language servers running at once, 1 to 16: one more stops the least recently
    /// used.
    pub max_servers: u32,
    /// The most resident memory of one server's processes, in MiB, 256 to 65536.
    pub memory_mib: u32,
    /// A server with no file of its language open stops after this many minutes, 1 to 1440.
    pub idle_minutes: u32,
    /// The languages (ids) whose servers never start.
    pub off: Vec<String>,
    /// The languages (ids) whose diagnostics are not shown (30.4b): some servers are noisy.
    pub diagnostics_off: Vec<String>,
    /// The user's own servers, before Hive's for the same files.
    pub servers: Vec<CodeServerSetting>,
}

impl Default for CodeSettings {
    fn default() -> Self {
        Self {
            max_servers: 4,
            memory_mib: 3072,
            idle_minutes: 10,
            off: Vec::new(),
            diagnostics_off: Vec::new(),
            servers: Vec::new(),
        }
    }
}

/// A language server from the settings (`code.servers`, spike §6.1).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CodeServerSetting {
    /// The language's id (letters, digits, `-` and `_`), as `code.off` names it.
    pub language: String,
    /// The files it serves: `*.ext`, or a whole file name.
    pub files: Vec<String>,
    /// The program: a name looked for on the login `PATH`, or an absolute path.
    pub program: String,
    /// Its arguments, each one as it is: never a shell string.
    pub args: Vec<String>,
    /// Whether it is a plugin's (31.2c), which the service puts after the user's own: never
    /// written, nor read.
    #[serde(skip)]
    pub plugin: bool,
}

/// A line of a worktree's file holding the searched text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchMatch {
    /// Relative to the worktree, `/`-separated.
    pub path: String,
    /// 1-based.
    pub line: u64,
    /// The line, cut at the service's length cap.
    pub text: String,
}

/// What a worktree's changes are compared with (9.11, 27.2); the app keeps the choice.
/// `"head"` and `"branch"` in JSON; the others as `{"turn":{"session":…}}`,
/// `{"past_turn":{"session":…,"n":…}}` and `{"commit":{"id":…}}`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffBase {
    /// Its `HEAD`: what is not committed yet.
    #[default]
    Head,
    /// The merge-base of its `HEAD` and the main worktree's branch (the branch 6.6 counts
    /// ahead/behind against): all the work of its branch, committed or not.
    Branch,
    /// The worktree as it was when the agent `session` started its last turn (27.2): the
    /// service's snapshot at its `UserPromptSubmit`.
    Turn { session: String },
    /// The worktree as it was when turn `n` of `session` started (37.13), while its snapshot is
    /// kept. The owner's only.
    PastTurn { session: String, n: u64 },
    /// A commit the user picked (27.2), by its full id (40 or 64 hex digits).
    Commit { id: String },
}

/// An agent with a usable snapshot of its last turn in a worktree (27.2): what
/// [`DiffBase::Turn`] can compare with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnBase {
    pub session: String,
    /// The agent's title, or the start of its session id.
    pub title: String,
    /// When the turn started (the snapshot's `UserPromptSubmit`).
    pub started_ms: u64,
    /// The snapshot finished after the agent's first edit of the turn: that edit may be
    /// missing from the diff.
    pub late: bool,
}

/// A commit of a worktree's history the user can compare with (27.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitInfo {
    /// The full id.
    pub id: String,
    pub short: String,
    /// Clipped by the service (100 characters).
    pub author: String,
    /// The commit time.
    pub time_ms: u64,
    /// Its first line, clipped by the service (200 characters).
    pub subject: String,
    /// Made on the worktree's branch since it left the main worktree's branch.
    pub on_branch: bool,
}

/// A file that differs from the base in a worktree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedFile {
    /// Relative to the worktree, `/`-separated.
    pub path: String,
    pub status: FileStatus,
    /// Where a renamed file came from.
    pub old_path: Option<String>,
    /// Lines added and removed; `None` for a binary (or too large) file.
    pub added: Option<u64>,
    pub removed: Option<u64>,
    /// What of it is staged (27.6); `None` when nothing of it is left to commit (a file only
    /// committed since the branch base).
    #[serde(default)]
    pub staged: Option<Staged>,
    /// Its seen mark in the diff against this base (27.1); `None`: not marked. Left out when
    /// `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<SeenMark>,
    /// Its text changed since it was marked, and the service still has the text of then:
    /// `OpenFile` can compare with it (37.12). The owner's marks only. Left out when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub since_seen: bool,
    /// What kind of file it is, for reading the changes in order (37.14). Left out when code.
    #[serde(default, skip_serializing_if = "FileClass::is_code")]
    pub class: FileClass,
}

/// What a changed file is to someone reading the changes (37.14), in reading order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileClass {
    Tests,
    /// Documents and settings.
    Docs,
    /// Written by a tool: a lockfile, or what the repository or the file itself says is.
    Generated,
    /// Moved or renamed with nothing in it changed.
    Renamed,
    /// Anything else: also a class of a later service's.
    #[default]
    #[serde(other)]
    Code,
}

impl FileClass {
    pub fn is_code(&self) -> bool {
        *self == Self::Code
    }

    /// Whether there is nothing in it to read: folded, and left out of "k of N seen".
    pub fn is_noise(self) -> bool {
        matches!(self, Self::Generated | Self::Renamed)
    }
}

/// A review comment on lines of a worktree's file (27.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewComment {
    /// Unique in its worktree.
    pub id: u64,
    /// The file, relative to the worktree, `/`-separated.
    pub file: String,
    /// Its lines (1-based, inclusive) where its code is now; where it last was when outdated.
    pub from: u32,
    pub to: u32,
    pub body: String,
    /// The text of its lines (the first few, each cut short) and of up to three lines on each
    /// side, as last found.
    pub code: Vec<String>,
    pub before: Vec<String>,
    pub after: Vec<String>,
    /// Who wrote it: their login (the service's user before 29.17).
    pub author: String,
    /// Their display name, set by the service (29.17); `None` on a comment written before it,
    /// or by someone with none: [`ReviewComment::shown_author`] is then the login. Left out
    /// when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_name: Option<String>,
    /// When it was written, in milliseconds since the Unix epoch.
    pub ms: u64,
    pub resolved: bool,
    /// Its code is gone from the file (changed or deleted): it stays listed, at its last place.
    pub outdated: bool,
    /// When its text was last edited (29.17), in milliseconds since the Unix epoch; `ms` stays
    /// when it was written. Left out when never.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited: Option<u64>,
    /// Whether the app it is sent to may edit it (its author's, 29.17) and delete it (its
    /// author's, or the owner's), set for each app by the service, never by an app, and never
    /// kept. Left out when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub can_edit: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub can_delete: bool,
}

impl ReviewComment {
    /// How its author is shown: their display name, else their login.
    pub fn shown_author(&self) -> &str {
        self.author_name.as_deref().unwrap_or(&self.author)
    }
}

/// A changed file marked seen (27.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeenMark {
    /// Its diff is the one it was marked on.
    Seen,
    /// Its diff changed since it was marked: unseen again.
    Changed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
    /// New and not yet added to git.
    Untracked,
}

/// Why a file was not saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaveError {
    /// The bytes on disk are not the version the app edited.
    Conflict,
    /// Over the service's size cap.
    TooLarge,
    /// Not a file inside a worktree of a followed project.
    InvalidPath,
    /// Writing failed.
    Io,
}

/// Why a folder cannot be added as a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectError {
    /// Empty or only whitespace.
    EmptyPath,
    NotAbsolute,
    /// Missing or unreadable.
    NotFound,
    NotADirectory,
    NotAGitRepository,
    /// The home folder, `/`, or a folder of Hive's or Claude's own (23.1): never followed
    /// as a folder project or a group.
    ProtectedFolder,
    /// Already followed in another space.
    InOtherSpace,
    /// A new project's name is not one path segment (23.2).
    InvalidName,
    /// A new project's folder exists already (23.2).
    NameTaken,
    /// Creating a new project's folder, or its `git init`, failed (23.2).
    CreateFailed,
    /// The project list could not be saved.
    Storage,
}

/// Provider-independent agent event, produced by an adapter from a raw hook payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentEvent {
    /// Adapter that produced the event, e.g. `claude-code`.
    pub provider: String,
    /// `HIVE_TERMINAL_ID` of the terminal the agent runs in.
    pub terminal_id: Option<String>,
    pub session_id: Option<String>,
    /// Set when the event comes from a subagent.
    pub subagent: Option<Subagent>,
    /// Working directory reported by the agent; places it under a worktree.
    pub cwd: Option<String>,
    pub kind: EventKind,
    /// A short description of the tool call a `ToolStarted`/`PermissionRequested` is about
    /// (e.g. "Editing src/x.ts"), for the sidebar.
    pub activity: Option<String>,
    /// What the dialog it opens asks (36.10), for the bell's list: see `AgentState`'s.
    pub asks: Option<String>,
    /// The provider payload, unchanged.
    pub raw: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subagent {
    pub id: String,
    pub agent_type: Option<String>,
    /// An agent team teammate's name (`teammate_name`), made fit to show and bounded by the
    /// adapter.
    pub teammate_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EventKind {
    SessionStarted,
    PromptSubmitted,
    ToolStarted {
        tool: Option<String>,
    },
    ToolFinished {
        tool: Option<String>,
    },
    ToolFailed {
        tool: Option<String>,
    },
    PermissionRequested {
        tool: Option<String>,
    },
    Notification {
        notification: Notification,
    },
    /// The agent finished its turn.
    TurnFinished,
    /// The turn ended because of an error (API, auth, limits).
    TurnFailed {
        error: Option<String>,
    },
    SubagentStarted,
    SubagentStopped,
    /// An agent team teammate ended its turn and stays alive (`TeammateIdle`).
    TeammateIdled,
    /// Compaction of the conversation began (`PreCompact`).
    CompactStarted,
    /// Compaction ended (`PostCompact`).
    CompactFinished,
    /// An MCP server asks the user for input (`Elicitation`).
    ElicitationRequested,
    SessionEnded {
        reason: Option<String>,
    },
    /// Hive created (or reused) the worktree `name` at `path` for the agent.
    WorktreeCreated {
        name: Option<String>,
        path: Option<String>,
    },
    /// Hive removed the worktree at `path` for the agent.
    WorktreeRemoved {
        path: Option<String>,
    },
    /// Any provider event without an internal meaning yet.
    Other {
        event: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Notification {
    PermissionPrompt,
    ElicitationDialog,
    ElicitationUrlDialog,
    ElicitationComplete,
    ElicitationResponse,
    IdlePrompt,
    AgentNeedsInput,
    QuotaAutoResumeFired,
    QuotaAutoResumeStale,
    QuotaAutoResumeDisabled,
    Other(String),
}

/// Why a turn failed (`StopFailure`'s `error`), of the account or of the service (36.11): it
/// stops every agent that depends on it. A failure of the agent's own request is none of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    RateLimit,
    AuthenticationFailed,
    OauthOrgNotAllowed,
    AccountOnHold,
    BillingError,
    ServerError,
    CloudCredentialError,
}

/// An agent stopped with others for one cause (36.11): the same reason, on the same account,
/// each within a minute of the one before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stop {
    pub reason: StopReason,
    /// The same for the agents that stopped together; one agent may be alone in it. Never used
    /// again by a later group of the same service.
    pub group: u64,
    /// The name of the Claude account, for the owner's apps only, when there are several.
    /// Omitted without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
}

/// Visual state of an agent ("Mapeamento de estados" in `docs/hive.md`). Declared from least
/// to most urgent, so the most urgent of several states is their `max`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    Ended,
    Idle,
    Working,
    WithSubagents,
    WaitingYou,
    Error,
    /// A question on screen (AskUserQuestion, an MCP form).
    WaitingAnswer,
    /// A plan waiting for approval (ExitPlanMode).
    WaitingPlan,
    WaitingPermission,
}

impl AgentState {
    /// Higher is more urgent: the declaration order, 0 (ended) to 8 (waiting for permission).
    pub fn urgency(self) -> u8 {
        self as u8
    }

    /// Needs the user (the "N pending" counter and F8): waiting for permission, a plan or an
    /// answer, error (urgency "alta") and waiting for you ("média").
    pub fn pending(self) -> bool {
        self >= AgentState::WaitingYou
    }

    /// Asks the user for an action (🟡 waiting for permission, a plan or an answer; 🔴 error):
    /// pending and more urgent than waiting for you.
    pub fn asks_action(self) -> bool {
        self > AgentState::WaitingYou
    }

    /// May be writing files: working, with subagents, or on a dialog about to go on. Quitting
    /// asks first for these (#18).
    pub fn writes(self) -> bool {
        matches!(
            self,
            AgentState::Working
                | AgentState::WithSubagents
                | AgentState::WaitingPermission
                | AgentState::WaitingPlan
                | AgentState::WaitingAnswer
        )
    }
}

/// A terminal's progress (OSC 9;4, 17.25): ConEmu's states 0 to 4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressState {
    /// No progress shown (0).
    None,
    /// `value` percent done (1).
    Normal,
    /// Failed at `value` percent (2).
    Error,
    /// Busy, with no percentage (3).
    Indeterminate,
    /// Paused, or a warning, at `value` percent (4).
    Paused,
}

/// What a person asks of an agent that waits for them (36.9, `mark_agent`), in place of what
/// they asked before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AgentMark {
    /// Pending again, looked at or not, until its state changes.
    Keep,
    /// Not pending until `at_ms` (wall clock, ms since the Unix epoch), then it alerts as a new
    /// pending agent does.
    Remind { at_ms: u64 },
    /// Neither: pending as its state and what the person saw say.
    Clear,
}

/// A space silenced for its owner (36.15, `silence_space`): its agents and terminals alert with
/// an inbox item alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Silence {
    /// Until when (wall clock, ms since the Unix epoch); none until it is turned on again.
    pub until_ms: Option<u64>,
    /// An agent that asks for an action (a permission, a plan, a question; or an error) alerts
    /// all the same.
    pub except_actions: bool,
}

/// Why an agent's new state alerts (a tone, an inbox item and, out of view, an OS
/// notification): it `Finished` (working or with subagents, then waiting for you), entered a
/// state that asks the user for an `Action` (waiting for permission, a plan or an answer, or
/// error: [`AgentState::asks_action`]; the Dock bounces, 17.16), or is `Waiting` for you
/// otherwise. An interrupt never alerts: the user caused it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Alert {
    Finished,
    Waiting,
    Action,
}

impl Alert {
    /// The alert of entering `state` other than by finishing: `Action` for a state that asks
    /// for an action, `Waiting` for waiting for you, none for a state that is not pending.
    pub fn entering(state: AgentState) -> Option<Alert> {
        if state.asks_action() {
            Some(Alert::Action)
        } else {
            state.pending().then_some(Alert::Waiting)
        }
    }
}

/// One live agent as `hive agents` shows it (28.10): what the app gets of it in
/// `agent_detected`, `agent_state`, `agent_title` and `agent_usage`. `hive agents --json` prints
/// these fields as they are, so a change here changes a documented output (`docs/architecture.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedAgent {
    /// The agent's session id.
    pub id: String,
    /// The terminal it runs in (its `HIVE_TERMINAL_ID`).
    pub terminal: u32,
    /// The ids of the followed project and worktree containing its `cwd` (a worktree's id is its
    /// path), `None` outside every followed project.
    pub project: Option<String>,
    pub worktree: Option<String>,
    pub cwd: Option<String>,
    /// Its session name, once known.
    pub title: Option<String>,
    /// Its displayed state, whether it is pending (needs the user) and since when (ms since the
    /// Unix epoch), as in `agent_state`.
    pub state: AgentState,
    pub pending: bool,
    pub since_ms: u64,
    /// What it is doing (its current tool call), `None` between turns.
    pub activity: Option<String>,
    pub subagents: Vec<SubagentState>,
    /// Its tokens, once read from its transcript, as in `agent_usage`.
    pub usage: Option<ListedUsage>,
}

/// An agent's tokens in [`ListedAgent`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedUsage {
    pub context_tokens: u64,
    pub context_limit: u64,
    pub output_tokens: u64,
}

/// One of an agent's background commands (28.8, `docs/spike/background-commands.md`): a
/// `run_in_background` Bash command or a `Monitor` watch, from its `PostToolUse` or Claude
/// Code's `background_tasks`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundCommand {
    /// Claude Code's task id.
    pub id: String,
    pub kind: BackgroundKind,
    /// The command line, cleaned and cut at 1000 characters; empty when not known.
    pub command: String,
    /// Claude's description of it, cut at 200 characters.
    pub description: Option<String>,
    /// The subagent that started it, when known.
    pub by: Option<String>,
    /// Wall clock (ms since the Unix epoch) when the service first saw it.
    pub since_ms: u64,
    /// How it ended, for the 10 s it stays listed afterwards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<BackgroundEnd>,
}

/// How a background command ended (28.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundEnd {
    pub status: BackgroundStatus,
    /// The exit code Claude Code's task notice named, when it named one.
    pub exit: Option<i32>,
    /// Wall clock (ms since the Unix epoch) when it ended.
    pub ms: u64,
    /// Whether it failed, as [`BackgroundAlert::of`] says, so the row shows it red.
    pub alert: BackgroundAlert,
}

/// What kind of background task a [`BackgroundCommand`] is: a shell command or a `Monitor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundKind {
    Shell,
    Monitor,
}

/// How a background command ended: Claude Code's task notice's status (`completed`,
/// `failed`, `stopped`), or `unknown` when it only left `background_tasks`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundStatus {
    Completed,
    Failed,
    Stopped,
    Unknown,
}

/// Whether a background command's end alerts (28.8): `failed` plays the tone (and an OS
/// notification out of view), `quiet` is only an inbox item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundAlert {
    Quiet,
    Failed,
}

impl BackgroundAlert {
    /// The alert of a command that ended with `status` and `exit`: `failed` for status
    /// `failed` or an exit code other than 0; a stopped or unknown end is quiet.
    pub fn of(status: BackgroundStatus, exit: Option<i32>) -> Self {
        let failed = match status {
            BackgroundStatus::Failed => true,
            BackgroundStatus::Completed => exit.is_some_and(|code| code != 0),
            BackgroundStatus::Stopped | BackgroundStatus::Unknown => false,
        };
        if failed {
            BackgroundAlert::Failed
        } else {
            BackgroundAlert::Quiet
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubagentState {
    pub id: String,
    pub agent_type: Option<String>,
    /// An agent team teammate's name, once a hook said it; the line shows it over `agent_type`.
    #[serde(default)]
    pub teammate_name: Option<String>,
    pub state: AgentState,
    /// The worktree it works in when that is its own (not its agent's): the worktree's id,
    /// shown nested under the subagent instead of at project level (#22).
    pub worktree: Option<String>,
    /// What it is doing (its current tool call), cleared when it stops.
    pub activity: Option<String>,
    /// Wall clock (ms since the Unix epoch) when its `state` began.
    pub since_ms: u64,
    /// The model (as in `agent_usage`) and the effort its own hooks say it runs with (36.18);
    /// left out until one does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<Effort>,
    /// It looks stuck (37.6), in `agent_state` only; left out when it does not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stuck: Option<Stuck>,
}

/// Why an agent or a subagent looks stuck (37.6), from its tool calls: the tool's name only
/// (untrusted text, cleaned and cut), never what it was called with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Stuck {
    /// The same call `times` times in the last `secs` seconds.
    Repeating { tool: String, times: u32, secs: u32 },
    /// One call running since `since_ms` (ms since the Unix epoch), past
    /// `agents.long_command_mins`.
    Long { tool: String, since_ms: u64 },
}

/// An agent's turns (37.8), from its hooks alone: which tools, never what they were called with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timeline {
    /// The service's clock as it was made (ms since the Unix epoch): what still goes on is
    /// measured up to here, and grows with the time since.
    pub at_ms: u64,
    /// The newest first; empty before its first turn.
    pub turns: Vec<TimelineTurn>,
    /// It had turns before these, no longer kept.
    pub earlier: bool,
    /// The turn asked for; `None` when there is none, or it is no longer kept.
    pub shown: Option<TurnLanes>,
}

/// One turn of an agent in `Timeline` (37.8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineTurn {
    /// What names it in this agent's timeline.
    pub n: u64,
    /// Wall clock (ms since the Unix epoch).
    pub start_ms: u64,
    /// How long the agent's own turn took, or has so far.
    pub ms: u64,
    pub how: BarState,
    /// False when Hive saw no prompt begin it: a background task did, or the prompt is gone.
    pub prompted: bool,
    /// Its tool calls, its subagents' too.
    pub calls: u32,
}

/// What a turn was made of (37.8): a lane for each tool, subagent, kind of dialog and for the
/// compactions, in the order they first appeared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnLanes {
    pub n: u64,
    /// From its start to the end of the last thing in it: past the turn's own end when a
    /// subagent outlived it.
    pub ms: u64,
    /// Some of what it did is no longer kept, so its totals are of the rest.
    pub partial: bool,
    /// How long some dialog was open for the user.
    pub waited: Total,
    pub lanes: Vec<Lane>,
}

/// The time something took, overlaps counted once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Total {
    pub ms: u64,
    /// It still grows.
    pub running: bool,
    /// Some of it is a guess ([`Bar::unsure`]).
    pub unsure: bool,
}

/// A lane of a turn (37.8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lane {
    pub kind: LaneKind,
    /// The tool's name, or the subagent's when it has one (untrusted text, cleaned and cut);
    /// `None` for the other kinds.
    pub name: Option<String>,
    /// Without the bars whose end nobody told ([`BarState::Unfinished`]).
    pub total: Total,
    /// A tool's calls, or those the subagent made.
    pub calls: u32,
    /// By start.
    pub bars: Vec<Bar>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LaneKind {
    /// The agent's own calls of one tool.
    Tool,
    /// One subagent's runs.
    Subagent,
    Compaction,
    /// A dialog open for the user, the agent's or a subagent's: a permission, a plan, a question.
    Permission,
    Plan,
    Answer,
}

/// One thing in a lane (37.8), in ms from the turn's start. A call's is the time it ran, without
/// its wait for a permission where that is known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bar {
    /// What names it in this agent's timeline.
    pub n: u64,
    pub start: u64,
    /// `None` while it goes on, or may. Of an [`BarState::Unfinished`] one, the latest it can have
    /// ended.
    pub end: Option<u64>,
    pub how: BarState,
    /// The subagent whose dialog or compaction it is; left out for the agent's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// No hook tells when a permission is given, so a wait took this long at most, its command's
    /// run in it, and a call that did not say how long it ran has no time but its end. Left out
    /// when it is known.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unsure: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarState {
    Running,
    /// A call that asked for the user's permission: not known to run yet.
    Asking,
    Ok,
    Failed,
    /// The user stopped it. A dialog: its turn ended with it open.
    Interrupted,
    /// Nothing said how it ended, nor when: a refused call, or one cut by an interrupt; a dialog the
    /// agent did something else beside, before anything told that it was answered.
    Unfinished,
}

/// A Claude Code effort level (36.18), as its hooks' `effort.level` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(frame: Frame) -> BytesMut {
        let mut buf = BytesMut::new();
        FrameCodec.encode(frame, &mut buf).unwrap();
        buf
    }

    #[test]
    fn terminal_frame_round_trips_with_big_endian_header() {
        let frame = Frame::terminal(0x0102_0304, &b"ls\r"[..]);
        let mut buf = encode(frame.clone());
        assert_eq!(&buf[..HEADER_LEN], &[1, 1, 2, 3, 4, 0, 0, 0, 3]);
        assert_eq!(FrameCodec.decode(&mut buf).unwrap(), Some(frame));
        assert!(buf.is_empty());
    }

    #[test]
    fn data_frames_carry_a_read_s_bytes_on_its_id() {
        let frame = Frame::data(7, &b"\x89PNG"[..]);
        let mut buf = encode(frame.clone());
        assert_eq!(&buf[..HEADER_LEN], &[2, 0, 0, 0, 7, 0, 0, 0, 4]);
        assert_eq!(FrameCodec.decode(&mut buf).unwrap(), Some(frame.clone()));
        assert!(matches!(frame.to_control(), Err(FrameError::NotControl)));
        let read = Control::ReadFile {
            id: 7,
            token: "t".into(),
            path: "a b.png".into(),
            offset: 0,
            len: READ_LIMIT,
        };
        assert_eq!(
            &Frame::control(0, &read).payload[..],
            br#"{"type":"read_file","id":7,"token":"t","path":"a b.png","offset":0,"len":1048576}"#
        );
        let range = Control::FileRange {
            id: 7,
            size: 4,
            mime: "image/png".into(),
            version: "4-1".into(),
            error: None,
        };
        assert_eq!(
            &Frame::control(0, &range).payload[..],
            br#"{"type":"file_range","id":7,"size":4,"mime":"image/png","version":"4-1","error":null}"#
        );
    }

    #[test]
    fn control_frame_round_trips() {
        let msg = Control::hello(Role::App, "0.1.0");
        let mut buf = encode(Frame::control(0, &msg));
        assert_eq!(buf[0], 0);
        let frame = FrameCodec.decode(&mut buf).unwrap().unwrap();
        assert_eq!(frame.to_control().unwrap(), msg);
        assert_eq!(
            msg,
            Control::Hello {
                protocol: PROTOCOL_VERSION,
                version: "0.1.0".into(),
                role: Role::App,
                keep_secs: None,
                app_id: None,
            }
        );
    }

    #[test]
    fn a_host_alias_is_one_safe_ssh_argument() {
        for ok in [
            "gpu-box",
            "user@lab.example",
            "h",
            "my_box.lan",
            "[fe80::1%en0]:22",
            &"a".repeat(HOST_ALIAS_LIMIT),
        ] {
            assert_eq!(check_host(ok), Ok(()), "{ok}");
        }
        let bad = [
            ("", "A host alias must not be empty".to_owned()),
            (
                &*"a".repeat(HOST_ALIAS_LIMIT + 1),
                "A host alias is at most 255 bytes".to_owned(),
            ),
            (
                "-F",
                r#"The host alias "-F" must not start with -"#.to_owned(),
            ),
        ];
        for (alias, error) in bad {
            assert_eq!(check_host(alias), Err(error));
        }
        // Spaces, control characters, anything a shell reads and anything not ASCII.
        let mut refused: Vec<String> = ["gpu box", "gpu\tbox", "gpu\u{1b}box", "gpu\nbox"]
            .map(str::to_owned)
            .into();
        refused.extend(
            "$`;|&<>()'\"\\*?!#~{}=,/+^"
                .chars()
                .map(|c| format!("gpu{c}box")),
        );
        refused.extend(["gpu\u{a0}box".to_owned(), "gpü".to_owned()]);
        for alias in refused {
            let error = check_host(&alias).unwrap_err();
            assert!(
                error.ends_with("may hold only letters, digits and . _ @ : % [ ] -"),
                "{alias:?}: {error}"
            );
        }
    }

    #[test]
    fn remote_settings_default_to_no_hosts_kept_a_day() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.remote.hosts, Vec::<String>::new());
        assert_eq!(settings.remote.keep_minutes, 1440);
        let remote: RemoteSettings = serde_json::from_str(r#"{"hosts":["gpu-box"]}"#).unwrap();
        assert_eq!(remote.hosts, ["gpu-box"]);
        assert_eq!(remote.keep_minutes, KEEP_MINUTES);
        // A file from before 29.12 joins nobody's Hive.
        assert_eq!(remote.joined, []);
    }

    #[test]
    fn a_joined_hive_is_named_by_its_owner_at_the_alias() {
        let joined = JoinedHost {
            alias: "gpu-box".into(),
            owner: "alice".into(),
        };
        assert_eq!(joined.name(), "alice@gpu-box");
        let json = r#"{"joined":[{"alias":"gpu-box","owner":"alice"}]}"#;
        let remote: RemoteSettings = serde_json::from_str(json).unwrap();
        assert_eq!(remote.joined, [joined]);
    }

    #[test]
    fn a_login_name_is_the_portable_unix_form() {
        for ok in [
            "alice",
            "_svc",
            "a",
            "bob-2",
            "x_y",
            &"a".repeat(LOGIN_LIMIT),
        ] {
            assert_eq!(check_login(ok), Ok(()), "{ok}");
        }
        assert_eq!(
            check_login(""),
            Err("A login name must not be empty".into())
        );
        assert_eq!(
            check_login(&"a".repeat(LOGIN_LIMIT + 1)),
            Err("A login name is at most 32 characters".into())
        );
        for bad in [
            "Alice", "1bob", "-x", "a b", "a;b", "a/b", "é", "a.b", "a'b", "a$b",
        ] {
            let error = format!(
                "The login name {bad:?} may hold only a-z, 0-9, _ and -, and starts with a letter or _"
            );
            assert_eq!(check_login(bad), Err(error), "{bad}");
        }
    }

    #[test]
    fn sharing_is_off_until_set_and_a_person_needs_only_a_login_and_a_role() {
        let sharing: Sharing = serde_json::from_str("{}").unwrap();
        assert_eq!(sharing, Sharing::default());
        assert!(!sharing.on);
        let json = r#"{"on":true,"people":[{"login":"bob","role":"viewer"}]}"#;
        let sharing: Sharing = serde_json::from_str(json).unwrap();
        let bob = Person {
            login: "bob".into(),
            display: String::new(),
            git_name: String::new(),
            git_email: String::new(),
            role: ShareRole::Viewer,
        };
        assert_eq!(sharing.people, [bob]);
        let role: ShareRole = serde_json::from_str(r#""collaborator""#).unwrap();
        assert_eq!(role, ShareRole::Collaborator);
        // A welcome names a teammate only when it is one.
        let welcome = Control::Welcome {
            version: "1".into(),
            distro: None,
            warning: None,
            you: None,
            shared: false,
        };
        let text = serde_json::to_string(&welcome).unwrap();
        assert!(!text.contains("you") && !text.contains("shared"), "{text}");
        let old: Control = serde_json::from_str(r#"{"type":"welcome","version":"1"}"#).unwrap();
        assert_eq!(old, welcome);
    }

    #[test]
    fn version_mismatch_counts_the_terminals_only_when_known() {
        let mismatch = |terminals| Control::VersionMismatch {
            protocol: 1,
            version: "0.1.0".into(),
            terminals,
        };
        let known = Frame::control(0, &mismatch(Some(3)));
        assert_eq!(
            &known.payload[..],
            br#"{"type":"version_mismatch","protocol":1,"version":"0.1.0","terminals":3}"#
        );
        let old = br#"{"type":"version_mismatch","protocol":1,"version":"0.1.0"}"#;
        assert_eq!(Frame::control(0, &mismatch(None)).payload[..], old[..]);
        let read: Control = serde_json::from_slice(old).unwrap();
        assert_eq!(read, mismatch(None));
    }

    #[test]
    fn hello_round_trips_with_and_without_the_remote_fields() {
        let round_trip = |msg: &Control| {
            let mut buf = encode(Frame::control(0, msg));
            FrameCodec.decode(&mut buf).unwrap().unwrap().to_control()
        };
        // Without them (the local app), the JSON is protocol 1's as before 26.15.
        let local = Control::hello(Role::App, "0.1.0");
        assert_eq!(
            &Frame::control(0, &local).payload[..],
            br#"{"type":"hello","protocol":1,"version":"0.1.0","role":"app"}"#
        );
        assert_eq!(round_trip(&local).unwrap(), local);
        // With them (a remote link).
        let remote = Control::Hello {
            protocol: PROTOCOL_VERSION,
            version: "0.1.0".into(),
            role: Role::App,
            keep_secs: Some(86_400),
            app_id: Some("a1".into()),
        };
        assert_eq!(
            &Frame::control(0, &remote).payload[..],
            br#"{"type":"hello","protocol":1,"version":"0.1.0","role":"app","keep_secs":86400,"app_id":"a1"}"#
        );
        assert_eq!(round_trip(&remote).unwrap(), remote);
        // The goodbye, both ways.
        for end in [true, false] {
            let bye = Control::Bye { end };
            assert_eq!(round_trip(&bye).unwrap(), bye);
        }
        let bye = Frame::control(0, &Control::Bye { end: true });
        assert_eq!(&bye.payload[..], br#"{"type":"bye","end":true}"#);
    }

    #[test]
    fn reattach_messages_round_trip() {
        let round_trip = |msg: &Control| {
            let mut buf = encode(Frame::control(0, msg));
            FrameCodec.decode(&mut buf).unwrap().unwrap().to_control()
        };
        let kept = Control::TerminalsKept {
            terminals: vec![KeptTerminal {
                channel: 3,
                cwd: "/r/src".into(),
                worktree: Some("/r".into()),
                account: "Work".into(),
                offset: 5_000_000_000,
            }],
        };
        assert_eq!(
            &Frame::control(0, &kept).payload[..],
            br#"{"type":"terminals_kept","terminals":[{"channel":3,"cwd":"/r/src","worktree":"/r","account":"Work","offset":5000000000}]}"#
        );
        assert_eq!(round_trip(&kept).unwrap(), kept);
        let attach = Control::AttachTerminal { from: 42 };
        assert_eq!(
            &Frame::control(3, &attach).payload[..],
            br#"{"type":"attach_terminal","from":42}"#
        );
        assert_eq!(round_trip(&attach).unwrap(), attach);
        let reset = Control::TerminalReset { offset: 7 };
        assert_eq!(
            &Frame::control(3, &reset).payload[..],
            br#"{"type":"terminal_reset","offset":7}"#
        );
        assert_eq!(round_trip(&reset).unwrap(), reset);
    }

    #[test]
    fn a_terminals_paths_round_trip() {
        let round_trip = |msg: &Control| {
            let mut buf = encode(Frame::control(3, msg));
            FrameCodec.decode(&mut buf).unwrap().unwrap().to_control()
        };
        let find = Control::FindPaths {
            query: 7,
            texts: vec!["src/a.ts:42:7".into(), "é/\u{0}\"".into()],
        };
        assert_eq!(
            &Frame::control(3, &find).payload[..],
            r#"{"type":"find_paths","query":7,"texts":["src/a.ts:42:7","é/\u0000\""]}"#.as_bytes()
        );
        assert_eq!(round_trip(&find).unwrap(), find);
        let found = Control::TerminalPaths {
            query: 7,
            worktree: Some("/r".into()),
            paths: vec![
                Some(TerminalPath {
                    path: "src/a.ts".into(),
                    line: Some(42),
                }),
                None,
            ],
        };
        assert_eq!(
            &Frame::control(3, &found).payload[..],
            br#"{"type":"terminal_paths","query":7,"worktree":"/r","paths":[{"path":"src/a.ts","line":42},null]}"#
        );
        assert_eq!(round_trip(&found).unwrap(), found);
    }

    #[test]
    fn control_messages_are_tagged_json() {
        let frame = Frame::control(3, &Control::Resize { cols: 80, rows: 24 });
        assert_eq!(
            &frame.payload[..],
            br#"{"type":"resize","cols":80,"rows":24}"#
        );
        let badge = Frame::control(2, &Control::Badge { text: "db".into() });
        assert_eq!(&badge.payload[..], br#"{"type":"badge","text":"db"}"#);
        let ack = Frame::control(2, &Control::Ack { bytes: 65536 });
        assert_eq!(&ack.payload[..], br#"{"type":"ack","bytes":65536}"#);
    }

    #[test]
    fn a_refusal_by_role_and_a_drop_past_a_cap_round_trip() {
        let refused = Control::NotAllowed {
            request: "save_file".into(),
        };
        let frame = Frame::control(0, &refused);
        assert_eq!(
            &frame.payload[..],
            br#"{"type":"not_allowed","request":"save_file"}"#
        );
        assert_eq!(frame.to_control().unwrap(), refused);
        let dropped = Control::Limit {
            message: "sent more than 1000 messages in a second".into(),
        };
        let frame = Frame::control(0, &dropped);
        assert_eq!(
            &frame.payload[..],
            br#"{"type":"limit","message":"sent more than 1000 messages in a second"}"#
        );
        assert_eq!(frame.to_control().unwrap(), dropped);
    }

    #[test]
    fn welcome_without_a_distro_still_decodes() {
        let frame = Frame {
            kind: FrameType::Control,
            channel: 0,
            payload: Bytes::from_static(br#"{"type":"welcome","version":"0.1.0"}"#),
        };
        let welcome = Control::Welcome {
            version: "0.1.0".into(),
            distro: None,
            warning: None,
            you: None,
            shared: false,
        };
        assert_eq!(frame.to_control().unwrap(), welcome);
    }

    #[test]
    fn usage_without_a_weekly_window_still_decodes() {
        let decode = |json: &'static [u8]| {
            let payload = Bytes::from_static(json);
            let channel = 0;
            let kind = FrameType::Control;
            Frame::to_control(&Frame {
                kind,
                channel,
                payload,
            })
            .unwrap()
        };
        let usage = SessionWindow {
            used_percentage: 7,
            resets_at: 9,
        };
        let old = br#"{"type":"session_usage","usage":{"used_percentage":7,"resets_at":9}}"#;
        let usage_only = Control::SessionUsage {
            usage: Some(usage),
            week: None,
            limit_at: None,
            week_limit_at: None,
        };
        assert_eq!(decode(old), usage_only);
        let old = br#"{"type":"statusline_usage","claude_dir":"/c","usage":{"used_percentage":7,"resets_at":9}}"#;
        let report = Control::StatuslineUsage {
            claude_dir: "/c".into(),
            usage: Some(usage),
            week: None,
            session: None,
        };
        assert_eq!(decode(old), report);
        // The 7-day window alone (28.1).
        let week_only = br#"{"type":"statusline_usage","claude_dir":"/c","week":{"used_percentage":7,"resets_at":9}}"#;
        let report = Control::StatuslineUsage {
            claude_dir: "/c".into(),
            usage: None,
            week: Some(usage),
            session: None,
        };
        assert_eq!(decode(week_only), report);
        // What its session's statusline says of it (36.17), alone, and with fields to come.
        let session = br#"{"type":"statusline_usage","claude_dir":"/c","session":{"id":"s","cache":{"expires_at":9,"recache_tokens":45000},"later":1}}"#;
        let report = |cache| Control::StatuslineUsage {
            claude_dir: "/c".into(),
            usage: None,
            week: None,
            session: Some(StatuslineSession {
                id: "s".into(),
                cache,
            }),
        };
        let warm = report(Some(PromptCache {
            expires_at: Some(9),
            recache_tokens: Some(45_000),
        }));
        assert_eq!(decode(session), warm);
        assert_eq!(Frame::control(0, &warm).to_control().unwrap(), warm);
        let bare = br#"{"type":"statusline_usage","claude_dir":"/c","session":{"id":"s"}}"#;
        assert_eq!(decode(bare), report(None));
        // A new one carries both.
        let both = Control::SessionUsage {
            usage: Some(usage),
            week: Some(usage),
            limit_at: Some(60),
            week_limit_at: None,
        };
        assert_eq!(Frame::control(0, &both).to_control().unwrap(), both);
        // The pace (17.23) and its alerts.
        let paced = br#"{"type":"session_usage","usage":{"used_percentage":7,"resets_at":9},"week":null,"limit_at":60,"week_limit_at":120}"#;
        assert_eq!(
            decode(paced),
            Control::SessionUsage {
                usage: Some(usage),
                week: None,
                limit_at: Some(60),
                week_limit_at: Some(120),
            }
        );
        let alert = Control::UsageAlert {
            window: UsageWindow::Week,
            threshold: 95,
            resets_at: 9,
        };
        let json = br#"{"type":"usage_alert","window":"week","threshold":95,"resets_at":9}"#;
        assert_eq!(decode(json), alert);
        assert_eq!(Frame::control(0, &alert).to_control().unwrap(), alert);
    }

    #[test]
    fn agent_messages_are_tagged_json() {
        let detected = Control::AgentDetected {
            id: "s".into(),
            project: Some("/r".into()),
            worktree: None,
            cwd: Some("/r/x".into()),
        };
        assert_eq!(
            &Frame::control(1, &detected).payload[..],
            br#"{"type":"agent_detected","id":"s","project":"/r","worktree":null,"cwd":"/r/x"}"#
        );
        let removed = Control::AgentRemoved { id: "s".into() };
        assert_eq!(Frame::control(1, &removed).to_control().unwrap(), removed);
    }

    #[test]
    fn listed_agents_are_tagged_json() {
        let list = Control::ListAgents;
        assert_eq!(
            &Frame::control(0, &list).payload[..],
            br#"{"type":"list_agents"}"#
        );
        let agent = ListedAgent {
            id: "s".into(),
            terminal: 2,
            project: Some("/r".into()),
            worktree: Some("/r".into()),
            cwd: Some("/r/x".into()),
            title: None,
            state: AgentState::WaitingYou,
            pending: true,
            since_ms: 7,
            activity: Some("Reading a.rs".into()),
            subagents: vec![],
            usage: Some(ListedUsage {
                context_tokens: 10,
                context_limit: 200_000,
                output_tokens: 3,
            }),
        };
        let listed = Control::AgentListed { agent };
        assert_eq!(
            std::str::from_utf8(&Frame::control(0, &listed).payload).unwrap(),
            r#"{"type":"agent_listed","agent":{"id":"s","terminal":2,"project":"/r","worktree":"/r","cwd":"/r/x","title":null,"state":"waiting_you","pending":true,"since_ms":7,"activity":"Reading a.rs","subagents":[],"usage":{"context_tokens":10,"context_limit":200000,"output_tokens":3}}}"#
        );
        assert_eq!(Frame::control(0, &listed).to_control().unwrap(), listed);
        let done = Control::AgentsListed;
        assert_eq!(
            &Frame::control(0, &done).payload[..],
            br#"{"type":"agents_listed"}"#
        );
    }

    #[test]
    fn background_commands_ride_on_agent_state_and_their_end_is_its_own_message() {
        let running = BackgroundCommand {
            id: "b1".into(),
            kind: BackgroundKind::Shell,
            command: "sleep 20".into(),
            description: Some("Wait".into()),
            by: None,
            since_ms: 3,
            ended: None,
        };
        let ended = BackgroundCommand {
            id: "m1".into(),
            kind: BackgroundKind::Monitor,
            command: String::new(),
            description: None,
            by: Some("a".into()),
            since_ms: 4,
            ended: Some(BackgroundEnd {
                status: BackgroundStatus::Unknown,
                exit: None,
                ms: 9,
                alert: BackgroundAlert::Quiet,
            }),
        };
        let msg = Control::AgentState {
            id: "s".into(),
            state: AgentState::WaitingYou,
            urgency: 4,
            pending: true,
            interrupted: false,
            alert: None,
            notify: false,
            subagents: vec![],
            activity: None,
            asks: None,
            asks_since_ms: None,
            since_ms: 5,
            background: vec![running, ended],
            kept: true,
            remind_at: Some(6),
            quiet: false,
            stop: None,
            failed: false,
            stuck: None,
        };
        assert_eq!(
            std::str::from_utf8(&Frame::control(1, &msg).payload).unwrap(),
            r#"{"type":"agent_state","id":"s","state":"waiting_you","urgency":4,"pending":true,"interrupted":false,"alert":null,"notify":false,"subagents":[],"activity":null,"since_ms":5,"background":[{"id":"b1","kind":"shell","command":"sleep 20","description":"Wait","by":null,"since_ms":3},{"id":"m1","kind":"monitor","command":"","description":null,"by":"a","since_ms":4,"ended":{"status":"unknown","exit":null,"ms":9,"alert":"quiet"}}],"kept":true,"remind_at":6}"#
        );
        assert_eq!(Frame::control(1, &msg).to_control().unwrap(), msg);
        let finished = Control::BackgroundFinished {
            agent: "s".into(),
            id: "b1".into(),
            kind: BackgroundKind::Shell,
            command: "make".into(),
            description: None,
            by: None,
            status: BackgroundStatus::Failed,
            exit: Some(3),
            secs: 12,
            alert: BackgroundAlert::Failed,
            notify: true,
            quiet: false,
        };
        assert_eq!(
            std::str::from_utf8(&Frame::control(1, &finished).payload).unwrap(),
            r#"{"type":"background_finished","agent":"s","id":"b1","kind":"shell","command":"make","description":null,"by":null,"status":"failed","exit":3,"secs":12,"alert":"failed","notify":true}"#
        );
        assert_eq!(Frame::control(1, &finished).to_control().unwrap(), finished);
        let statuses = [
            BackgroundStatus::Completed,
            BackgroundStatus::Stopped,
            BackgroundStatus::Unknown,
        ];
        assert_eq!(
            serde_json::to_string(&statuses).unwrap(),
            r#"["completed","stopped","unknown"]"#
        );
    }

    #[test]
    fn a_background_command_failed_on_its_status_or_a_non_zero_exit_never_when_stopped() {
        use BackgroundAlert::{Failed, Quiet};
        use BackgroundStatus as S;
        let cases = [
            (S::Failed, None, Failed),
            (S::Failed, Some(0), Failed),
            (S::Completed, Some(3), Failed),
            (S::Completed, Some(-1), Failed),
            (S::Completed, Some(0), Quiet),
            (S::Completed, None, Quiet),
            (S::Stopped, Some(3), Quiet),
            (S::Stopped, None, Quiet),
            (S::Unknown, Some(1), Quiet),
            (S::Unknown, None, Quiet),
        ];
        for (status, exit, alert) in cases {
            assert_eq!(
                BackgroundAlert::of(status, exit),
                alert,
                "{status:?} {exit:?}"
            );
        }
    }

    #[test]
    fn agent_state_is_tagged_json() {
        let msg = Control::AgentState {
            id: "s".into(),
            state: AgentState::WaitingPermission,
            urgency: 8,
            pending: true,
            interrupted: false,
            alert: Some(Alert::Action),
            notify: true,
            subagents: vec![SubagentState {
                id: "a".into(),
                agent_type: None,
                teammate_name: None,
                state: AgentState::WithSubagents,
                worktree: Some("/r/.claude/worktrees/w".into()),
                activity: Some("Reading a.rs".into()),
                since_ms: 7,
                model: None,
                effort: None,
                stuck: None,
            }],
            activity: None,
            asks: None,
            asks_since_ms: None,
            since_ms: 5,
            background: vec![],
            kept: false,
            remind_at: None,
            quiet: false,
            stop: None,
            failed: false,
            stuck: None,
        };
        assert_eq!(
            &Frame::control(1, &msg).payload[..],
            br#"{"type":"agent_state","id":"s","state":"waiting_permission","urgency":8,"pending":true,"interrupted":false,"alert":"action","notify":true,"subagents":[{"id":"a","agent_type":null,"teammate_name":null,"state":"with_subagents","worktree":"/r/.claude/worktrees/w","activity":"Reading a.rs","since_ms":7}],"activity":null,"since_ms":5}"#
        );
        assert_eq!(Frame::control(1, &msg).to_control().unwrap(), msg);
        // An older service's `writing` (24.11) is an unknown key now, and ignored.
        let old: Control = serde_json::from_str(
            r#"{"type":"agent_state","id":"s","state":"waiting_permission","urgency":8,"pending":true,"interrupted":false,"alert":"action","notify":true,"writing":true,"subagents":[{"id":"a","agent_type":null,"state":"with_subagents","worktree":"/r/.claude/worktrees/w","activity":"Reading a.rs","since_ms":7,"writing":true}],"activity":null,"since_ms":5}"#,
        )
        .unwrap();
        assert_eq!(old, msg);
        let alerts = [Some(Alert::Finished), Some(Alert::Waiting), None];
        let alerts = serde_json::to_string(&alerts).unwrap();
        assert_eq!(alerts, r#"["finished","waiting",null]"#);
        // Entering a state: an action for 🟡 and 🔴, waiting for 🟠, none when not pending.
        let entering = [
            (AgentState::WaitingPermission, Some(Alert::Action)),
            (AgentState::WaitingPlan, Some(Alert::Action)),
            (AgentState::WaitingAnswer, Some(Alert::Action)),
            (AgentState::Error, Some(Alert::Action)),
            (AgentState::WaitingYou, Some(Alert::Waiting)),
            (AgentState::WithSubagents, None),
            (AgentState::Working, None),
            (AgentState::Idle, None),
            (AgentState::Ended, None),
        ];
        for (state, alert) in entering {
            assert_eq!((state, Alert::entering(state)), (state, alert));
            assert_eq!(state.asks_action(), alert == Some(Alert::Action));
        }
    }

    #[test]
    fn terminal_and_subagent_worktree_messages_are_tagged_json() {
        let opened = Control::TerminalOpened {
            worktree: Some("/r".into()),
            account: "Work".into(),
        };
        assert_eq!(
            &Frame::control(1, &opened).payload[..],
            br#"{"type":"terminal_opened","worktree":"/r","account":"Work"}"#
        );
        // One from before 21.7 has no account.
        let old: Control =
            serde_json::from_str(r#"{"type":"terminal_opened","worktree":null}"#).unwrap();
        let unnamed = Control::TerminalOpened {
            worktree: None,
            account: String::new(),
        };
        assert_eq!(old, unnamed);
        // Without an account: the current one (12.2); with one, `null` is the default account.
        let open: Control =
            serde_json::from_str(r#"{"type":"open_terminal","cwd":"/r","cols":80,"rows":24}"#)
                .unwrap();
        let current = Control::OpenTerminal {
            cwd: "/r".into(),
            cols: 80,
            rows: 24,
            account: None,
        };
        assert_eq!(open, current);
        let default = Control::OpenTerminal {
            cwd: "/r".into(),
            cols: 80,
            rows: 24,
            account: Some(AccountDir::default()),
        };
        assert_eq!(
            &Frame::control(1, &default).payload[..],
            br#"{"type":"open_terminal","cwd":"/r","cols":80,"rows":24,"account":{"config_dir":null}}"#
        );
        let owned = Control::SubagentWorktrees {
            worktrees: vec!["/r/.claude/worktrees/a".into()],
        };
        assert_eq!(
            &Frame::control(0, &owned).payload[..],
            br#"{"type":"subagent_worktrees","worktrees":["/r/.claude/worktrees/a"]}"#
        );
        for msg in [opened, owned] {
            assert_eq!(Frame::control(0, &msg).to_control().unwrap(), msg);
        }
    }

    #[test]
    fn agent_states_are_ordered_by_urgency() {
        use AgentState::*;
        let most_urgent_first = [
            WaitingPermission,
            WaitingPlan,
            WaitingAnswer,
            Error,
            WaitingYou,
            WithSubagents,
            Working,
            Idle,
            Ended,
        ];
        assert!(most_urgent_first.windows(2).all(|w| w[0] > w[1]));
        let urgency: Vec<u8> = most_urgent_first.iter().map(|s| s.urgency()).collect();
        assert_eq!(urgency, [8, 7, 6, 5, 4, 3, 2, 1, 0]);
        let pending: Vec<bool> = most_urgent_first.iter().map(|s| s.pending()).collect();
        assert_eq!(
            pending,
            [true, true, true, true, true, false, false, false, false]
        );
        let writes: Vec<bool> = most_urgent_first.iter().map(|s| s.writes()).collect();
        assert_eq!(
            writes,
            [true, true, true, false, false, true, true, false, false]
        );
        let json = serde_json::to_string(&most_urgent_first).unwrap();
        assert_eq!(
            json,
            r#"["waiting_permission","waiting_plan","waiting_answer","error","waiting_you","with_subagents","working","idle","ended"]"#
        );
    }

    #[test]
    fn space_messages_are_tagged_json_with_defaults_for_missing_keys() {
        let create: Control =
            serde_json::from_str(r#"{"type":"create_space","name":"Work","env":{}}"#).unwrap();
        let env = SpaceEnv::default();
        let expected = Control::CreateSpace {
            name: "Work".into(),
            env: env.clone(),
        };
        assert_eq!(create, expected);
        let spaces = Control::Spaces {
            spaces: vec![Space {
                id: "default".into(),
                name: "Default".into(),
                projects: vec!["/r".into()],
                groups: vec![],
                env: SpaceEnv {
                    git_email: Some("a@b".into()),
                    ..env
                },
            }],
            current: "default".into(),
        };
        assert_eq!(
            serde_json::to_string(&spaces).unwrap(),
            r#"{"type":"spaces","spaces":[{"id":"default","name":"Default","projects":["/r"],"env":{"git_name":null,"git_email":"a@b","gh_account":null,"claude_account":null}}],"current":"default"}"#
        );
        let accounts = Control::GhAccounts {
            gh_config_dir: Some("/g".into()),
            accounts: vec![GhLogin {
                host: "github.com".into(),
                login: "me".into(),
                active: true,
                logged_in: false,
            }],
            problem: None,
        };
        assert_eq!(
            serde_json::to_string(&accounts).unwrap(),
            r#"{"type":"gh_accounts","gh_config_dir":"/g","accounts":[{"host":"github.com","login":"me","active":true,"logged_in":false}],"problem":null}"#
        );
        let list: Control =
            serde_json::from_str(r#"{"type":"list_gh_accounts","gh_config_dir":null}"#).unwrap();
        assert_eq!(
            list,
            Control::ListGhAccounts {
                gh_config_dir: None
            }
        );
        let logins = Control::ClaudeLogins {
            logins: vec![
                ClaudeLogin {
                    config_dir: None,
                    name: "Default".into(),
                    logged_in: true,
                },
                ClaudeLogin {
                    config_dir: Some("/w".into()),
                    name: "Work".into(),
                    logged_in: false,
                },
            ],
            claude: true,
        };
        assert_eq!(
            serde_json::to_string(&logins).unwrap(),
            r#"{"type":"claude_logins","logins":[{"config_dir":null,"name":"Default","logged_in":true},{"config_dir":"/w","name":"Work","logged_in":false}],"claude":true}"#
        );
        // Without the fields 27.11 added: no name, and no `claude` found.
        let old: Control = serde_json::from_str(
            r#"{"type":"claude_logins","logins":[{"config_dir":null,"logged_in":true}]}"#,
        )
        .unwrap();
        let unnamed = ClaudeLogin {
            config_dir: None,
            name: String::new(),
            logged_in: true,
        };
        assert_eq!(
            old,
            Control::ClaudeLogins {
                logins: vec![unnamed],
                claude: false
            }
        );
        let list: Control = serde_json::from_str(r#"{"type":"list_claude_logins"}"#).unwrap();
        assert_eq!(list, Control::ListClaudeLogins);
        let bare: Space = serde_json::from_str(r#"{"id":"x","name":"X"}"#).unwrap();
        assert!(bare.projects.is_empty() && bare.env == SpaceEnv::default());
        for msg in [
            Control::UpdateSpace {
                id: "x".into(),
                name: "X".into(),
                env: SpaceEnv::default(),
            },
            Control::DeleteSpace { id: "x".into() },
            Control::SelectSpace { id: "x".into() },
            Control::SilenceSpace {
                id: "x".into(),
                silence: None,
            },
            Control::Silences {
                spaces: BTreeMap::from([(
                    "x".into(),
                    Silence {
                        until_ms: None,
                        except_actions: false,
                    },
                )]),
            },
            Control::SpaceFailed {
                message: "m".into(),
            },
            Control::Notice {
                message: "m".into(),
            },
            Control::SwitchGhAccount {
                gh_config_dir: None,
                account: GhAccount {
                    host: "github.com".into(),
                    login: "me".into(),
                },
            },
            Control::GetGhIdentity {
                gh_config_dir: Some("/g".into()),
                account: GhAccount {
                    host: "github.com".into(),
                    login: "me".into(),
                },
            },
            Control::RemoveProject { id: "/r".into() },
            Control::InitGit { id: "/f".into() },
            Control::CreateProject {
                parent: "/p".into(),
                name: "n".into(),
                git: true,
            },
            Control::CreateDir {
                parent: "/p".into(),
                name: "n".into(),
            },
            Control::DirCreated {
                parent: "/p".into(),
                name: "n".into(),
            },
            Control::CreateDirFailed {
                parent: "/p".into(),
                name: "n".into(),
                message: "m".into(),
            },
            Control::ProjectRemoved { id: "/r".into() },
            Control::RemoveProjectFailed {
                id: "/r".into(),
                message: "m".into(),
            },
        ] {
            assert_eq!(Frame::control(0, &msg).to_control().unwrap(), msg);
        }
        let remove = Control::RemoveProject { id: "/r".into() };
        let json = serde_json::to_string(&remove).unwrap();
        assert_eq!(json, r#"{"type":"remove_project","id":"/r"}"#);
        let other = serde_json::to_string(&ProjectError::InOtherSpace).unwrap();
        assert_eq!(other, r#""in_other_space""#);
        let init = serde_json::to_string(&Control::InitGit { id: "/f".into() }).unwrap();
        assert_eq!(init, r#"{"type":"init_git","id":"/f"}"#);
        let kept = serde_json::to_string(&ProjectError::ProtectedFolder).unwrap();
        assert_eq!(kept, r#""protected_folder""#);
        let create = Control::CreateProject {
            parent: "/p".into(),
            name: "n".into(),
            git: false,
        };
        let json = serde_json::to_string(&create).unwrap();
        assert_eq!(
            json,
            r#"{"type":"create_project","parent":"/p","name":"n","git":false}"#
        );
        let dir = Control::CreateDir {
            parent: "/p".into(),
            name: "n".into(),
        };
        let json = serde_json::to_string(&dir).unwrap();
        assert_eq!(json, r#"{"type":"create_dir","parent":"/p","name":"n"}"#);
        let errors = [
            ProjectError::InvalidName,
            ProjectError::NameTaken,
            ProjectError::CreateFailed,
        ]
        .map(|e| serde_json::to_string(&e).unwrap());
        assert_eq!(
            errors,
            [r#""invalid_name""#, r#""name_taken""#, r#""create_failed""#]
        );
    }

    #[test]
    fn project_messages_are_tagged_json() {
        let worktree = Worktree {
            id: "/r".into(),
            name: "main".into(),
            path: "/r".into(),
            branch: Some("main".into()),
            main: true,
            claude: false,
            status: None,
            review_of: None,
        };
        let project = Project {
            id: "/r".into(),
            name: "r".into(),
            path: "/r".into(),
            worktrees: vec![worktree],
            error: None,
            group: false,
            folder: false,
            parent: None,
            jj: true,
            trunk: Some("main".into()),
        };
        let msg = Control::ProjectAdded {
            project: project.clone(),
        };
        assert_eq!(Frame::control(0, &msg).to_control().unwrap(), msg);
        let created = Control::ProjectCreated {
            project,
            path: "/r".into(),
        };
        assert_eq!(Frame::control(0, &created).to_control().unwrap(), created);
        let json = serde_json::to_string(&created).unwrap();
        assert!(json.starts_with(r#"{"type":"project_created","project":{"#));
        assert!(json.ends_with(r#","path":"/r"}"#));
        // From a service without groups (14.1) or jj (28.26): neither a group nor in one.
        let older = br#"{"id":"/r","name":"r","path":"/r","worktrees":[],"error":null}"#;
        let project: Project = serde_json::from_slice(older).unwrap();
        assert_eq!(
            (project.group, project.folder, project.parent),
            (false, false, None)
        );
        assert_eq!((project.jj, project.trunk), (false, None));
        let failed = Control::AddProjectFailed {
            path: "x".into(),
            error: ProjectError::NotAGitRepository,
            message: "m".into(),
        };
        assert_eq!(
            &Frame::control(0, &failed).payload[..],
            br#"{"type":"add_project_failed","path":"x","error":"not_a_git_repository","message":"m"}"#
        );
    }

    #[test]
    fn worktree_messages_are_tagged_json() {
        let create = Control::CreateWorktree {
            project: "/r".into(),
            name: "x".into(),
            base: None,
        };
        assert_eq!(
            &Frame::control(0, &create).payload[..],
            br#"{"type":"create_worktree","project":"/r","name":"x","base":null}"#
        );
        let issue = Control::CreateIssueWorktree {
            project: "/r".into(),
            number: 42,
            base: Some("main".into()),
        };
        assert_eq!(
            &Frame::control(0, &issue).payload[..],
            br#"{"type":"create_issue_worktree","project":"/r","number":42,"base":"main"}"#
        );
        let branches = Control::Branches {
            project: "/r".into(),
            local: vec!["main".into()],
            remote: vec!["origin/main".into()],
            current: Some("main".into()),
            error: None,
        };
        assert_eq!(Frame::control(0, &branches).to_control().unwrap(), branches);
    }

    #[test]
    fn file_messages_are_tagged_json() {
        let files = Control::Files {
            path: "/r".into(),
            files: vec!["a/b.rs".into()],
            ignored: vec![".env".into(), "target/".into()],
            truncated: false,
        };
        assert_eq!(
            &Frame::control(0, &files).payload[..],
            br#"{"type":"files","path":"/r","files":["a/b.rs"],"ignored":[".env","target/"],"truncated":false}"#
        );
        let expand = Control::ExpandIgnored {
            path: "/r".into(),
            folders: vec!["target".into()],
        };
        assert_eq!(
            &Frame::control(0, &expand).payload[..],
            br#"{"type":"expand_ignored","path":"/r","folders":["target"]}"#
        );
        assert_eq!(Frame::control(0, &expand).to_control().unwrap(), expand);
        let watch = Control::WatchWorktree {
            path: "/r".into(),
            base: DiffBase::Branch,
        };
        assert_eq!(
            &Frame::control(0, &watch).payload[..],
            br#"{"type":"watch_worktree","path":"/r","base":"branch"}"#
        );
        assert_eq!(Frame::control(0, &watch).to_control().unwrap(), watch);
        assert_eq!(
            &Frame::control(0, &Control::UnwatchWorktree).payload[..],
            br#"{"type":"unwatch_worktree"}"#
        );
        let view = Control::View {
            terminal: Some(3),
            focused: true,
            visible: false,
            worktree: None,
            tab: None,
            line: None,
            following: None,
        };
        assert_eq!(
            &Frame::control(0, &view).payload[..],
            br#"{"type":"view","terminal":3,"focused":true,"visible":false,"worktree":null,"tab":null,"line":null,"following":null}"#
        );
        // An app that names no place: nothing of presence.
        let bare = br#"{"type":"view","terminal":3,"focused":true,"visible":false}"#;
        assert_eq!(serde_json::from_slice::<Control>(bare).unwrap(), view);
        let placed = Control::View {
            terminal: None,
            focused: true,
            visible: true,
            worktree: Some("/r".into()),
            tab: Some(multiplayer::ViewTab::File {
                path: "src/a.rs".into(),
            }),
            line: Some(40),
            following: Some(multiplayer::Following {
                name: "bob".into(),
                app: "a1".into(),
            }),
        };
        let frame = Frame::control(0, &placed);
        assert_eq!(
            &frame.payload[..],
            br#"{"type":"view","terminal":null,"focused":true,"visible":true,"worktree":"/r","tab":{"kind":"file","path":"src/a.rs"},"line":40,"following":{"name":"bob","app":"a1"}}"#
        );
        assert_eq!(frame.to_control().unwrap(), placed);
        let presence = Control::Presence { people: vec![] };
        let frame = Frame::control(0, &presence);
        assert_eq!(&frame.payload[..], br#"{"type":"presence","people":[]}"#);
        assert_eq!(frame.to_control().unwrap(), presence);
    }

    #[test]
    fn review_comments_are_tagged_json() {
        let comments = Control::Comments {
            path: "/r".into(),
            comments: vec![ReviewComment {
                id: 7,
                file: "a.rs".into(),
                from: 2,
                to: 3,
                body: "why?".into(),
                code: vec!["x".into()],
                before: vec![],
                after: vec!["y".into()],
                author: "me".into(),
                author_name: None,
                ms: 9,
                resolved: false,
                outdated: true,
                edited: None,
                can_edit: false,
                can_delete: false,
            }],
        };
        assert_eq!(
            &Frame::control(0, &comments).payload[..],
            br#"{"type":"comments","path":"/r","comments":[{"id":7,"file":"a.rs","from":2,"to":3,"body":"why?","code":["x"],"before":[],"after":["y"],"author":"me","ms":9,"resolved":false,"outdated":true}]}"#
        );
        assert_eq!(Frame::control(0, &comments).to_control().unwrap(), comments);
        let comment = ReviewComment {
            id: 7,
            file: "a.rs".into(),
            from: 2,
            to: 3,
            body: "why?".into(),
            code: vec![],
            before: vec![],
            after: vec![],
            author: "me".into(),
            author_name: None,
            ms: 9,
            resolved: false,
            outdated: false,
            edited: None,
            can_edit: false,
            can_delete: false,
        };
        assert_eq!(comment.shown_author(), "me");
        // A display name set by the service goes along and is what is shown.
        let named = ReviewComment {
            author_name: Some("Me Myself".into()),
            ..comment
        };
        let json = serde_json::to_string(&named).unwrap();
        assert!(
            json.contains(r#""author":"me","author_name":"Me Myself","ms":9"#),
            "{json}"
        );
        assert_eq!(serde_json::from_str::<ReviewComment>(&json).unwrap(), named);
        assert_eq!(named.shown_author(), "Me Myself");
        // The rights the service gives the app it is sent to go along only when true.
        let mine = ReviewComment {
            edited: Some(10),
            can_edit: true,
            can_delete: true,
            ..named.clone()
        };
        let json = serde_json::to_string(&mine).unwrap();
        assert!(
            json.ends_with(r#""outdated":false,"edited":10,"can_edit":true,"can_delete":true}"#),
            "{json}"
        );
        assert_eq!(serde_json::from_str::<ReviewComment>(&json).unwrap(), mine);
        let read = Control::ReadMention { id: "7".into() };
        assert_eq!(
            &Frame::control(0, &read).payload[..],
            br#"{"type":"read_mention","id":"7"}"#
        );
        assert_eq!(Frame::control(0, &read).to_control().unwrap(), read);
        let every = Control::AlertFor { every: true };
        assert_eq!(
            &Frame::control(0, &every).payload[..],
            br#"{"type":"alert_for","every":true}"#
        );
        assert_eq!(Frame::control(0, &every).to_control().unwrap(), every);
        for (mark, json) in [
            (AgentMark::Keep, r#"{"kind":"keep"}"#),
            (
                AgentMark::Remind { at_ms: 5 },
                r#"{"kind":"remind","at_ms":5}"#,
            ),
            (AgentMark::Clear, r#"{"kind":"clear"}"#),
        ] {
            let id = "s".to_owned();
            let asked = Control::MarkAgent { id, mark };
            let want = format!(r#"{{"type":"mark_agent","id":"s","mark":{json}}}"#);
            assert_eq!(&Frame::control(0, &asked).payload[..], want.as_bytes());
            assert_eq!(Frame::control(0, &asked).to_control().unwrap(), asked);
        }
        let none = Control::Mentions { items: vec![] };
        assert_eq!(
            &Frame::control(0, &none).payload[..],
            br#"{"type":"mentions","items":[]}"#
        );
        assert_eq!(Frame::control(0, &none).to_control().unwrap(), none);
        let edit = Control::EditComment {
            path: "/r".into(),
            id: 2,
            body: "b2".into(),
        };
        assert_eq!(
            &Frame::control(0, &edit).payload[..],
            br#"{"type":"edit_comment","path":"/r","id":2,"body":"b2"}"#
        );
        assert_eq!(Frame::control(0, &edit).to_control().unwrap(), edit);
        let add = Control::AddComment {
            path: "/r".into(),
            file: "a.rs".into(),
            from: 1,
            to: 1,
            body: "b".into(),
        };
        assert_eq!(
            &Frame::control(0, &add).payload[..],
            br#"{"type":"add_comment","path":"/r","file":"a.rs","from":1,"to":1,"body":"b"}"#
        );
        for request in [
            add,
            Control::ListComments { path: "/r".into() },
            Control::ResolveComment {
                path: "/r".into(),
                id: 1,
                resolved: true,
            },
            Control::DeleteComment {
                path: "/r".into(),
                id: 1,
            },
        ] {
            assert_eq!(Frame::control(0, &request).to_control().unwrap(), request);
        }
    }

    #[test]
    fn changes_are_tagged_json() {
        let changes_by = |seen_by, not_marked: Option<String>| Control::Changes {
            path: "/r".into(),
            base: DiffBase::Head,
            branch: Some("main".into()),
            base_error: Some("e".into()),
            files: vec![ChangedFile {
                path: "b".into(),
                status: FileStatus::Renamed,
                old_path: Some("a".into()),
                added: Some(1),
                removed: None,
                staged: Some(Staged::Partly),
                seen: None,
                class: FileClass::Code,
                since_seen: false,
            }],
            added: 1,
            removed: 0,
            error: None,
            turns: vec![TurnBase {
                session: "s".into(),
                title: "t".into(),
                started_ms: 5,
                late: true,
            }],
            seen_by,
            not_marked,
        };
        let changes = changes_by(Vec::new(), None);
        assert_eq!(
            &Frame::control(0, &changes).payload[..],
            br#"{"type":"changes","path":"/r","base":"head","branch":"main","base_error":"e","files":[{"path":"b","status":"renamed","old_path":"a","added":1,"removed":null,"staged":"partly"}],"added":1,"removed":0,"error":null,"turns":[{"session":"s","title":"t","started_ms":5,"late":true}]}"#
        );
        // A service before 27.2 sends no turns.
        let old = br#"{"type":"changes","path":"/r","base":"branch","branch":null,"base_error":null,"files":[],"added":0,"removed":0,"error":null}"#;
        let old = serde_json::from_slice::<Control>(old).unwrap();
        assert!(matches!(old, Control::Changes { turns, .. } if turns.is_empty()));
        // Other people's counts (29.17) go along when there are some.
        let seen = changes_by(
            vec![multiplayer::SeenBy {
                name: "bob".into(),
                count: 1,
                noise: 0,
            }],
            None,
        );
        let json = serde_json::to_string(&seen).unwrap();
        assert!(
            json.ends_with(r#""seen_by":[{"name":"bob","count":1}]}"#),
            "{json}"
        );
        assert_eq!(serde_json::from_str::<Control>(&json).unwrap(), seen);
        // So does the file not marked, as it changed since it was shown (37.12).
        let refused = changes_by(Vec::new(), Some("b".into()));
        let json = serde_json::to_string(&refused).unwrap();
        assert!(json.ends_with(r#","not_marked":"b"}"#), "{json}");
        assert_eq!(serde_json::from_str::<Control>(&json).unwrap(), refused);
        let list = Control::ListChanges {
            path: "/r".into(),
            base: DiffBase::Branch,
        };
        assert_eq!(Frame::control(0, &list).to_control().unwrap(), list);
        for (base, json) in [
            (
                DiffBase::Turn {
                    session: "s".into(),
                },
                r#"{"turn":{"session":"s"}}"#,
            ),
            (
                DiffBase::PastTurn {
                    session: "s".into(),
                    n: 2,
                },
                r#"{"past_turn":{"session":"s","n":2}}"#,
            ),
            (
                DiffBase::Commit { id: "ab".into() },
                r#"{"commit":{"id":"ab"}}"#,
            ),
        ] {
            assert_eq!(serde_json::to_string(&base).unwrap(), json);
            let list = Control::OpenFile {
                worktree: "/r".into(),
                path: "a".into(),
                base,
                since_seen: false,
            };
            assert_eq!(Frame::control(0, &list).to_control().unwrap(), list);
        }
        let commits = Control::Commits {
            path: "/r".into(),
            commits: vec![CommitInfo {
                id: "abc".into(),
                short: "ab".into(),
                author: "A".into(),
                time_ms: 1000,
                subject: "s".into(),
                on_branch: true,
            }],
            truncated: false,
            error: None,
        };
        assert_eq!(
            &Frame::control(0, &commits).payload[..],
            br#"{"type":"commits","path":"/r","commits":[{"id":"abc","short":"ab","author":"A","time_ms":1000,"subject":"s","on_branch":true}],"truncated":false,"error":null}"#
        );
        let list = Control::ListCommits { path: "/r".into() };
        assert_eq!(
            &Frame::control(0, &list).payload[..],
            br#"{"type":"list_commits","path":"/r"}"#
        );
        // A file's seen mark (27.1), left out when it has none.
        let files = [ChangedFile {
            path: "b".into(),
            status: FileStatus::Modified,
            old_path: None,
            added: None,
            removed: None,
            staged: None,
            seen: Some(SeenMark::Changed),
            class: FileClass::Code,
            since_seen: false,
        }];
        let json = serde_json::to_string(&files[0]).unwrap();
        assert!(
            json.ends_with(r#""removed":null,"staged":null,"seen":"changed"}"#),
            "{json}"
        );
        let back: ChangedFile = serde_json::from_str(&json).unwrap();
        assert_eq!(back, files[0]);
        // The text it was marked with is kept (37.12): left out when not.
        let offered = ChangedFile {
            since_seen: true,
            ..files[0].clone()
        };
        let json = serde_json::to_string(&offered).unwrap();
        assert!(
            json.ends_with(r#","seen":"changed","since_seen":true}"#),
            "{json}"
        );
        assert_eq!(serde_json::from_str::<ChangedFile>(&json).unwrap(), offered);
        // Its class (37.14), left out for code; one of a later service's reads as code.
        for (class, name, noise) in [
            (FileClass::Tests, "tests", false),
            (FileClass::Docs, "docs", false),
            (FileClass::Generated, "generated", true),
            (FileClass::Renamed, "renamed", true),
        ] {
            let of_class = ChangedFile {
                class,
                ..files[0].clone()
            };
            let json = serde_json::to_string(&of_class).unwrap();
            let end = format!(r#""seen":"changed","class":"{name}"}}"#);
            assert!(json.ends_with(&end), "{json}");
            assert_eq!(
                serde_json::from_str::<ChangedFile>(&json).unwrap(),
                of_class
            );
            assert_eq!(class.is_noise(), noise);
            let later = json.replace(name, "of_a_later_hive");
            assert_eq!(
                serde_json::from_str::<ChangedFile>(&later).unwrap(),
                files[0]
            );
        }
        assert!(!FileClass::Code.is_noise());
        let mark = Control::MarkSeen {
            path: "/r".into(),
            base: DiffBase::Head,
            files: vec!["b".into()],
            seen: true,
            shown: None,
        };
        assert_eq!(
            &Frame::control(0, &mark).payload[..],
            br#"{"type":"mark_seen","path":"/r","base":"head","files":["b"],"seen":true}"#
        );
        assert_eq!(Frame::control(0, &mark).to_control().unwrap(), mark);
        // As it was shown (37.12).
        let mark = Control::MarkSeen {
            path: "/r".into(),
            base: DiffBase::Head,
            files: vec!["b".into()],
            seen: true,
            shown: Some("2-ab".into()),
        };
        let frame = Frame::control(0, &mark);
        assert!(frame.payload.ends_with(br#","seen":true,"shown":"2-ab"}"#));
        assert_eq!(frame.to_control().unwrap(), mark);
    }

    #[test]
    fn session_messages_are_tagged_json() {
        let session = Session {
            id: "s".into(),
            project: "/r".into(),
            worktree: "/r".into(),
            cwd: "/r/src".into(),
            title: Some("t".into()),
            last_role: Some(SessionRole::Assistant),
            last_text: Some("done".into()),
            messages: 2,
            model: None,
            branch: Some("main".into()),
            context_tokens: 3,
            output_tokens: 4,
            updated_ms: 5,
            log: "/c/s.jsonl".into(),
            state: AgentState::Ended,
            running: false,
            config_dir: Some("/c".into()),
            resume_command: Some("cd '/r/src' && claude --resume s".into()),
            files_changed: 2,
        };
        let sessions = Control::Sessions {
            sessions: vec![session],
            error: None,
            truncated: true,
        };
        assert_eq!(
            &Frame::control(0, &sessions).payload[..],
            br#"{"type":"sessions","sessions":[{"id":"s","project":"/r","worktree":"/r","cwd":"/r/src","title":"t","last_role":"assistant","last_text":"done","messages":2,"model":null,"branch":"main","context_tokens":3,"output_tokens":4,"updated_ms":5,"log":"/c/s.jsonl","state":"ended","running":false,"config_dir":"/c","resume_command":"cd '/r/src' && claude --resume s","files_changed":2}],"error":null,"truncated":true}"#
        );
        let usage = Control::AgentUsage {
            id: "s".into(),
            context_tokens: 1,
            context_limit: 200_000,
            output_tokens: 2,
            model: None,
            effort: None,
        };
        assert_eq!(
            &Frame::control(0, &usage).payload[..],
            br#"{"type":"agent_usage","id":"s","context_tokens":1,"context_limit":200000,"output_tokens":2}"#
        );
        let locate = Control::LocateSession {
            id: "s".into(),
            target: SessionTarget::Folder,
        };
        assert_eq!(
            &Frame::control(0, &locate).payload[..],
            br#"{"type":"locate_session","id":"s","target":"folder"}"#
        );
        let moved = Control::MoveSession {
            id: "s".into(),
            config_dir: Some("/w".into()),
        };
        assert_eq!(
            &Frame::control(0, &moved).payload[..],
            br#"{"type":"move_session","id":"s","config_dir":"/w"}"#
        );
        let resume = Control::ResumeSession {
            id: "s".into(),
            fork: true,
            account: Some(AccountDir {
                config_dir: Some("/w".into()),
            }),
            typed: false,
            cols: 80,
            rows: 24,
        };
        assert_eq!(
            &Frame::control(3, &resume).payload[..],
            br#"{"type":"resume_session","id":"s","fork":true,"account":{"config_dir":"/w"},"cols":80,"rows":24}"#
        );
        // No account asked: the service picks it.
        let picked: Control = serde_json::from_str(
            r#"{"type":"resume_session","id":"s","fork":false,"cols":80,"rows":24}"#,
        )
        .unwrap();
        let expected = Control::ResumeSession {
            id: "s".into(),
            fork: false,
            account: None,
            typed: false,
            cols: 80,
            rows: 24,
        };
        assert_eq!(picked, expected);
        // Only typed (38.13).
        let typed = r#"{"type":"resume_session","id":"s","fork":false,"account":null,"typed":true,"cols":80,"rows":24}"#;
        let asked: Control = serde_json::from_str(typed).unwrap();
        assert!(
            matches!(asked, Control::ResumeSession { typed: true, .. }),
            "{asked:?}"
        );
        assert_eq!(&Frame::control(3, &asked).payload[..], typed.as_bytes());
        let restore = Control::RestoreSessions {
            sessions: vec![OpenSession {
                id: "s".into(),
                cwd: "/r".into(),
                config_dir: None,
            }],
        };
        assert_eq!(
            &Frame::control(0, &restore).payload[..],
            br#"{"type":"restore_sessions","sessions":[{"id":"s","cwd":"/r","config_dir":null}]}"#
        );
        // One kept before accounts (12.2) ran as the default account.
        let old: OpenSession = serde_json::from_str(r#"{"id":"s","cwd":"/r"}"#).unwrap();
        assert_eq!(old.config_dir, None);
        for message in [
            Control::AgentTitle {
                id: "s".into(),
                title: "t".into(),
            },
            Control::ListSessions,
            Control::DeleteSession { id: "s".into() },
            Control::SessionDeleted { id: "s".into() },
            Control::DeleteSessionFailed {
                id: "s".into(),
                message: "m".into(),
            },
            Control::SessionLocated {
                id: "s".into(),
                target: SessionTarget::Log,
                windows_path: None,
                error: Some("e".into()),
            },
            Control::SessionMoved {
                id: "s".into(),
                config_dir: None,
            },
            Control::MoveSessionFailed {
                id: "s".into(),
                message: "m".into(),
            },
            Control::ResumeSessionFailed {
                id: "s".into(),
                message: "m".into(),
            },
        ] {
            assert_eq!(Frame::control(0, &message).to_control().unwrap(), message);
        }
    }

    #[test]
    fn the_turn_history_and_restores_round_trip() {
        let turn = RestoreFrom::Turn {
            session: "s".into(),
            n: Some(2),
        };
        let files = TurnFiles {
            paths: vec!["a".into()],
            total: 1,
        };
        let file = |path: &str, change| RestoreFile {
            path: path.into(),
            change,
        };
        for (message, json) in [
            (
                Control::ListTurns { path: "/r".into() },
                r#"{"type":"list_turns","path":"/r"}"#,
            ),
            (
                Control::Turns {
                    path: "/r".into(),
                    turns: vec![PastTurn {
                        session: "s".into(),
                        n: 2,
                        title: "claude".into(),
                        prompt: Some("fix it".into()),
                        started_ms: 5,
                        late: false,
                        files: Some(files.clone()),
                    }],
                    saves: vec![SavedFiles {
                        id: 7,
                        made_ms: 6,
                        undo: true,
                        files,
                    }],
                    error: None,
                },
                r#"{"type":"turns","path":"/r","turns":[{"session":"s","n":2,"title":"claude","prompt":"fix it","started_ms":5,"late":false,"files":{"paths":["a"],"total":1}}],"saves":[{"id":7,"made_ms":6,"undo":true,"files":{"paths":["a"],"total":1}}],"error":null}"#,
            ),
            (
                Control::PlanRestore {
                    path: "/r".into(),
                    from: turn.clone(),
                    file: Some("a".into()),
                },
                r#"{"type":"plan_restore","path":"/r","from":{"turn":{"session":"s","n":2}},"file":"a"}"#,
            ),
            (
                Control::RestorePlan {
                    path: "/r".into(),
                    from: RestoreFrom::Save { id: 7 },
                    file: None,
                    files: vec![
                        file("a", RestoreChange::Write),
                        file("b", RestoreChange::Delete),
                        file("c", RestoreChange::BringBack),
                    ],
                    kept: vec![KeptFile {
                        path: "d".into(),
                        why: "w".into(),
                    }],
                    token: "t".into(),
                    error: None,
                },
                r#"{"type":"restore_plan","path":"/r","from":{"save":{"id":7}},"file":null,"files":[{"path":"a","change":"write"},{"path":"b","change":"delete"},{"path":"c","change":"bring_back"}],"kept":[{"path":"d","why":"w"}],"token":"t","error":null}"#,
            ),
            (
                Control::Restore {
                    path: "/r".into(),
                    from: turn,
                    file: None,
                    token: "t".into(),
                },
                r#"{"type":"restore","path":"/r","from":{"turn":{"session":"s","n":2}},"file":null,"token":"t"}"#,
            ),
            (
                Control::UndoRestore {
                    path: "/r".into(),
                    save: 7,
                },
                r#"{"type":"undo_restore","path":"/r","save":7}"#,
            ),
            (
                Control::Restored {
                    path: "/r".into(),
                    files: 3,
                    save: Some(8),
                    undone: true,
                    error: None,
                },
                r#"{"type":"restored","path":"/r","files":3,"save":8,"undone":true,"error":null}"#,
            ),
        ] {
            let frame = Frame::control(0, &message);
            assert_eq!(std::str::from_utf8(&frame.payload).unwrap(), json);
            assert_eq!(frame.to_control().unwrap(), message);
        }
    }

    #[test]
    fn archived_worktrees_round_trip() {
        for (message, json) in [
            (
                Control::PlanArchive { path: "/w".into() },
                r#"{"type":"plan_archive","path":"/w"}"#,
            ),
            (
                Control::ArchiveWorktree {
                    path: "/w".into(),
                    token: "t".into(),
                    accepted: vec![ArchiveRisk::Running, ArchiveRisk::Script],
                },
                r#"{"type":"archive_worktree","path":"/w","token":"t","accepted":["running","script"]}"#,
            ),
            (
                Control::ArchiveWorktreeFailed {
                    path: "/w".into(),
                    message: "m".into(),
                    risk: None,
                },
                r#"{"type":"archive_worktree_failed","path":"/w","message":"m","risk":null}"#,
            ),
            (Control::ListArchives, r#"{"type":"list_archives"}"#),
            (
                Control::PlanArchiveRestore { id: 7 },
                r#"{"type":"plan_archive_restore","id":7}"#,
            ),
            (
                Control::RestoreArchive {
                    id: 7,
                    path: "/w".into(),
                    branch: None,
                },
                r#"{"type":"restore_archive","id":7,"path":"/w","branch":null}"#,
            ),
            (
                Control::DeleteArchive { id: 7 },
                r#"{"type":"delete_archive","id":7}"#,
            ),
            (
                Control::MeasureWorktrees {
                    project: "/r".into(),
                },
                r#"{"type":"measure_worktrees","project":"/r"}"#,
            ),
            (Control::StopMeasuring, r#"{"type":"stop_measuring"}"#),
        ] {
            let frame = Frame::control(0, &message);
            assert_eq!(std::str::from_utf8(&frame.payload).unwrap(), json);
            assert_eq!(frame.to_control().unwrap(), message);
        }
    }

    #[test]
    fn moved_code_round_trips() {
        let block = |old_path: Option<&str>| MovedBlock {
            side: LineSide::Base,
            line: 3,
            lines: 14,
            other: MovedEnd {
                path: "b.rs".into(),
                old_path: old_path.map(Into::into),
                line: 120,
            },
            changed: true,
        };
        for (message, json) in [
            (
                Control::GetMoved {
                    worktree: "/r".into(),
                    path: "a.rs".into(),
                    base: DiffBase::Head,
                },
                r#"{"type":"get_moved","worktree":"/r","path":"a.rs","base":"head"}"#,
            ),
            (
                Control::Moved {
                    worktree: "/r".into(),
                    path: "a.rs".into(),
                    base: DiffBase::Branch,
                    version: Some("v".into()),
                    base_version: None,
                    blocks: vec![block(None), block(Some("o.rs"))],
                    too_large: 2,
                    error: None,
                },
                r#"{"type":"moved","worktree":"/r","path":"a.rs","base":"branch","version":"v","base_version":null,"blocks":[{"side":"base","line":3,"lines":14,"other":{"path":"b.rs","line":120},"changed":true},{"side":"base","line":3,"lines":14,"other":{"path":"b.rs","old_path":"o.rs","line":120},"changed":true}],"too_large":2,"error":null}"#,
            ),
        ] {
            assert_eq!(serde_json::to_string(&message).unwrap(), json);
            assert_eq!(serde_json::from_str::<Control>(json).unwrap(), message);
        }
        // A service before 37.16 gives no version of the base.
        let file = r#"{"type":"file","worktree":"/r","path":"a","content":null,"base":null,"version":null,"binary":false,"too_large":false,"error":null}"#;
        let read = serde_json::from_str(file).unwrap();
        let none = matches!(
            read,
            Control::File {
                base_version: None,
                ..
            }
        );
        assert!(none, "{read:?}");
    }

    #[test]
    fn a_timeline_round_trips() {
        let bar = |end, how, by: Option<&str>| Bar {
            n: 6,
            start: 1,
            end,
            how,
            by: by.map(str::to_owned),
            unsure: by.is_some(),
        };
        let lanes = [
            (LaneKind::Tool, "tool", Some("Bash")),
            (LaneKind::Subagent, "subagent", None),
            (LaneKind::Compaction, "compaction", None),
            (LaneKind::Permission, "permission", None),
            (LaneKind::Plan, "plan", None),
            (LaneKind::Answer, "answer", None),
        ];
        let hows = [
            (BarState::Running, "running"),
            (BarState::Asking, "asking"),
            (BarState::Ok, "ok"),
            (BarState::Failed, "failed"),
            (BarState::Interrupted, "interrupted"),
            (BarState::Unfinished, "unfinished"),
        ];
        for ((kind, kind_word, name), (how, how_word)) in lanes.into_iter().zip(hows) {
            let message = Control::Timeline {
                id: "s".into(),
                timeline: Timeline {
                    at_ms: 9,
                    turns: vec![TimelineTurn {
                        n: 1,
                        start_ms: 2,
                        ms: 3,
                        how,
                        prompted: true,
                        calls: 4,
                    }],
                    earlier: false,
                    shown: Some(TurnLanes {
                        n: 1,
                        ms: 5,
                        partial: true,
                        waited: Total::default(),
                        lanes: vec![Lane {
                            kind,
                            name: name.map(str::to_owned),
                            total: Total {
                                ms: 6,
                                running: true,
                                unsure: true,
                            },
                            calls: 7,
                            bars: vec![bar(None, how, None), bar(Some(8), how, Some("Explore"))],
                        }],
                    }),
                },
            };
            let name = name.map_or("null".to_owned(), |name| format!("\"{name}\""));
            let json = format!(
                concat!(
                    r#"{{"type":"timeline","id":"s","timeline":{{"at_ms":9,"turns":["#,
                    r#"{{"n":1,"start_ms":2,"ms":3,"how":"{how}","prompted":true,"calls":4}}],"#,
                    r#""earlier":false,"shown":{{"n":1,"ms":5,"partial":true,"#,
                    r#""waited":{{"ms":0,"running":false,"unsure":false}},"lanes":[{{"kind":"{kind}","#,
                    r#""name":{name},"total":{{"ms":6,"running":true,"unsure":true}},"calls":7,"bars":["#,
                    r#"{{"n":6,"start":1,"end":null,"how":"{how}"}},"#,
                    r#"{{"n":6,"start":1,"end":8,"how":"{how}","by":"Explore","unsure":true}}]}}]}}}}}}"#
                ),
                how = how_word,
                kind = kind_word,
                name = name,
            );
            let frame = Frame::control(0, &message);
            assert_eq!(std::str::from_utf8(&frame.payload).unwrap(), json);
            assert_eq!(frame.to_control().unwrap(), message);
        }
        for (message, json) in [
            (
                Control::WatchTimeline {
                    id: "s".into(),
                    turn: None,
                },
                r#"{"type":"watch_timeline","id":"s","turn":null}"#,
            ),
            (
                Control::WatchTimeline {
                    id: "s".into(),
                    turn: Some(3),
                },
                r#"{"type":"watch_timeline","id":"s","turn":3}"#,
            ),
            (Control::UnwatchTimeline, r#"{"type":"unwatch_timeline"}"#),
        ] {
            let frame = Frame::control(0, &message);
            assert_eq!(frame.payload, json.as_bytes());
            assert_eq!(frame.to_control().unwrap(), message);
        }
    }

    #[test]
    fn the_resources_round_trip() {
        let process = ProcessUse {
            pid: 7,
            started: 8,
            name: "node vite".into(),
            cpu: Some(1500),
            memory: 9,
        };
        for (message, json) in [
            (Control::WatchResources, r#"{"type":"watch_resources"}"#),
            (Control::UnwatchResources, r#"{"type":"unwatch_resources"}"#),
            (
                Control::Resources {
                    available: true,
                    memory: MemoryKind::Footprint,
                    terminals: vec![TerminalUse {
                        id: 1,
                        cwd: "/r".into(),
                        worktree: Some("/r".into()),
                        opener: None,
                        agent: Some(TerminalAgent {
                            id: "s".into(),
                            title: None,
                        }),
                        cpu: None,
                        memory: 9,
                        processes: Vec::new(),
                        more: 1,
                    }],
                    left: vec![LeftProcess {
                        process,
                        cwd: Some("/r".into()),
                        worktree: None,
                        below: vec!["esbuild".into()],
                        below_more: 2,
                    }],
                    left_more: 0,
                },
                concat!(
                    r#"{"type":"resources","available":true,"memory":"footprint","terminals":["#,
                    r#"{"id":1,"cwd":"/r","worktree":"/r","opener":null,"#,
                    r#""agent":{"id":"s","title":null},"cpu":null,"memory":9,"processes":[],"more":1}],"#,
                    r#""left":[{"pid":7,"started":8,"name":"node vite","cpu":1500,"memory":9,"#,
                    r#""cwd":"/r","worktree":null,"below":["esbuild"],"below_more":2}],"left_more":0}"#
                ),
            ),
            (
                Control::Resources {
                    available: false,
                    memory: MemoryKind::Resident,
                    terminals: Vec::new(),
                    left: Vec::new(),
                    left_more: 0,
                },
                r#"{"type":"resources","available":false,"memory":"resident","terminals":[],"left":[],"left_more":0}"#,
            ),
            (
                Control::EndProcess { pid: 7, started: 8 },
                r#"{"type":"end_process","pid":7,"started":8}"#,
            ),
            (
                Control::ProcessEnded {
                    pid: 7,
                    started: 8,
                    error: Some("e".into()),
                },
                r#"{"type":"process_ended","pid":7,"started":8,"error":"e"}"#,
            ),
        ] {
            let frame = Frame::control(0, &message);
            assert_eq!(frame.payload, json.as_bytes());
            assert_eq!(frame.to_control().unwrap(), message);
        }
    }

    #[test]
    fn the_resume_card_and_notes_round_trip() {
        let session = NoteTarget::Session { id: "s".into() };
        let worktree = NoteTarget::Worktree { path: "/r".into() };
        for (message, json) in [
            (
                Control::GetUsageHistory {
                    days: vec![1, 2],
                    all_accounts: true,
                },
                r#"{"type":"get_usage_history","days":[1,2],"all_accounts":true}"#,
            ),
            (
                Control::UsageHistory {
                    days: vec![UsageDay {
                        from_ms: 1,
                        tokens: UsageTokens {
                            input: 1,
                            output: 2,
                            cache_read: 3,
                            cache_written: 4,
                        },
                    }],
                    all_accounts: true,
                    account: "Work".into(),
                    accounts: 1,
                    projects: vec![],
                    since_ms: 5,
                    missing_ms: Some(6),
                    counting: Some(UsageCounting { done: 1, total: 2 }),
                    error: None,
                },
                r#"{"type":"usage_history","days":[{"from_ms":1,"tokens":{"input":1,"output":2,"cache_read":3,"cache_written":4}}],"all_accounts":true,"account":"Work","accounts":1,"projects":[],"since_ms":5,"missing_ms":6,"counting":{"done":1,"total":2},"error":null}"#,
            ),
            (
                Control::GetResumeCard { id: "s".into() },
                r#"{"type":"get_resume_card","id":"s"}"#,
            ),
            (
                Control::ResumeCard {
                    id: "s".into(),
                    prompt: Some("fix it".into()),
                    answer: Some("done".into()),
                    files: Some(TurnFiles {
                        paths: vec!["a.rs".into()],
                        total: 3,
                    }),
                },
                r#"{"type":"resume_card","id":"s","prompt":"fix it","answer":"done","files":{"paths":["a.rs"],"total":3}}"#,
            ),
            (
                Control::ResumeCard {
                    id: "s".into(),
                    prompt: None,
                    answer: None,
                    files: None,
                },
                r#"{"type":"resume_card","id":"s","prompt":null,"answer":null,"files":null}"#,
            ),
            (
                Control::SetNote {
                    target: session.clone(),
                    text: "test the login".into(),
                },
                r#"{"type":"set_note","target":{"kind":"session","id":"s"},"text":"test the login"}"#,
            ),
            (
                Control::Notes {
                    items: vec![Note {
                        target: worktree,
                        text: "n".into(),
                    }],
                },
                r#"{"type":"notes","items":[{"target":{"kind":"worktree","path":"/r"},"text":"n"}]}"#,
            ),
            (
                Control::EditPrompt {
                    path: "/t/p".into(),
                },
                r#"{"type":"edit_prompt","path":"/t/p"}"#,
            ),
            (Control::PromptShown, r#"{"type":"prompt_shown"}"#),
            (
                Control::PromptOpened {
                    prompt: "1".into(),
                    content: "a".into(),
                },
                r#"{"type":"prompt_opened","prompt":"1","content":"a"}"#,
            ),
            (
                Control::SetPrompt {
                    prompt: "1".into(),
                    content: "a".into(),
                },
                r#"{"type":"set_prompt","prompt":"1","content":"a"}"#,
            ),
            (
                Control::ClosePrompt {
                    prompt: "1".into(),
                    content: None,
                },
                r#"{"type":"close_prompt","prompt":"1","content":null}"#,
            ),
            (
                Control::PromptClosed { prompt: "1".into() },
                r#"{"type":"prompt_closed","prompt":"1"}"#,
            ),
            (
                Control::PromptEnded { prompt: "1".into() },
                r#"{"type":"prompt_ended","prompt":"1"}"#,
            ),
            (
                Control::PromptFailed {
                    prompt: "1".into(),
                    message: "m".into(),
                },
                r#"{"type":"prompt_failed","prompt":"1","message":"m"}"#,
            ),
            (
                Control::NoteFailed {
                    message: "m".into(),
                },
                r#"{"type":"note_failed","message":"m"}"#,
            ),
        ] {
            let frame = Frame::control(0, &message);
            assert_eq!(&frame.payload[..], json.as_bytes());
            assert_eq!(frame.to_control().unwrap(), message);
        }
    }

    #[test]
    fn search_messages_are_tagged_json() {
        let results = Control::SearchResults {
            worktree: "/r".into(),
            query: "q".into(),
            matches: vec![SearchMatch {
                path: "a".into(),
                line: 3,
                text: "q!".into(),
            }],
            truncated: false,
            error: None,
        };
        assert_eq!(
            &Frame::control(0, &results).payload[..],
            br#"{"type":"search_results","worktree":"/r","query":"q","matches":[{"path":"a","line":3,"text":"q!"}],"truncated":false,"error":null}"#
        );
        let search = Control::SearchFiles {
            worktree: "/r".into(),
            query: "q".into(),
        };
        assert_eq!(Frame::control(0, &search).to_control().unwrap(), search);
    }

    #[test]
    fn dirs_messages_are_tagged_json() {
        let dirs = Control::Dirs {
            path: "C:\\".into(),
            windows: true,
            linux_path: Some("/mnt/c".into()),
            parent: None,
            dirs: vec![Dir {
                name: "Users".into(),
                git: false,
            }],
            error: None,
            warning: Some("w".into()),
            claude: true,
        };
        assert_eq!(
            &Frame::control(0, &dirs).payload[..],
            br#"{"type":"dirs","path":"C:\\","windows":true,"linux_path":"/mnt/c","parent":null,"dirs":[{"name":"Users","git":false}],"error":null,"warning":"w","claude":true}"#
        );
        let list = Control::ListDirs {
            path: String::new(),
            windows: false,
            hidden: true,
        };
        assert_eq!(Frame::control(0, &list).to_control().unwrap(), list);
        // An app from before `hidden` asks for the visible ones.
        let old = br#"{"type":"list_dirs","path":"","windows":false}"#;
        let list = Control::ListDirs {
            path: String::new(),
            windows: false,
            hidden: false,
        };
        let frame = Frame {
            kind: FrameType::Control,
            channel: 0,
            payload: Bytes::from_static(old),
        };
        assert_eq!(frame.to_control().unwrap(), list);
    }

    #[test]
    fn conflicts_leave_out_their_zeros() {
        let with = |more, old| ConflictWith {
            worktree: None,
            name: "main".into(),
            files: vec!["a".into()],
            more,
            absent: if old { vec!["a".into()] } else { Vec::new() },
            old,
        };
        let message = |unchecked, more, old| Control::Conflicts {
            project: "/r".into(),
            worktrees: vec![WorktreeConflicts {
                path: "/r/w".into(),
                with: vec![with(more, old)],
                large: if old {
                    vec![with(0, false)]
                } else {
                    Vec::new()
                },
                unchecked,
            }],
        };
        for (msg, json) in [
            (
                message(Vec::new(), 0, false),
                r#"{"type":"conflicts","project":"/r","worktrees":[{"path":"/r/w","with":[{"worktree":null,"name":"main","files":["a"]}]}]}"#,
            ),
            (
                message(
                    vec![Unchecked {
                        why: NotCompared::Git,
                        others: 2,
                    }],
                    1,
                    true,
                ),
                r#"{"type":"conflicts","project":"/r","worktrees":[{"path":"/r/w","with":[{"worktree":null,"name":"main","files":["a"],"more":1,"absent":["a"],"old":true}],"large":[{"worktree":null,"name":"main","files":["a"]}],"unchecked":[{"why":"git","others":2}]}]}"#,
            ),
        ] {
            let frame = Frame::control(0, &msg);
            assert_eq!(&frame.payload[..], json.as_bytes());
            assert_eq!(frame.to_control().unwrap(), msg);
        }
    }

    #[test]
    fn worktree_status_is_tagged_json() {
        let with_lines = |added, removed| Control::WorktreeStatus {
            path: "/r/w".into(),
            status: Some(WorktreeStatus {
                changes: 3,
                added,
                removed,
                ahead: Some(2),
                behind: None,
                merged: false,
                last_commit_ms: 1000,
            }),
        };
        let status = with_lines(12, 4);
        assert_eq!(
            &Frame::control(0, &status).payload[..],
            br#"{"type":"worktree_status","path":"/r/w","status":{"changes":3,"added":12,"removed":4,"ahead":2,"behind":null,"merged":false,"last_commit_ms":1000}}"#
        );
        assert_eq!(Frame::control(0, &status).to_control().unwrap(), status);
        // A service from before the line counts is still read: none.
        let old = br#"{"type":"worktree_status","path":"/r/w","status":{"changes":3,"ahead":2,"behind":null,"merged":false,"last_commit_ms":1000}}"#;
        assert_eq!(
            serde_json::from_slice::<Control>(old).unwrap(),
            with_lines(0, 0)
        );
    }

    #[test]
    fn worktree_menu_messages_are_tagged_json() {
        let remove = Control::RemoveWorktree {
            path: "/r/w".into(),
            force: true,
        };
        assert_eq!(
            &Frame::control(0, &remove).payload[..],
            br#"{"type":"remove_worktree","path":"/r/w","force":true}"#
        );
        let rename = Control::RenameWorktree {
            path: "/r/w".into(),
            name: "x".into(),
        };
        assert_eq!(
            &Frame::control(0, &rename).payload[..],
            br#"{"type":"rename_worktree","path":"/r/w","name":"x"}"#
        );
        let failed = Control::RenameWorktreeFailed {
            path: "/r/w".into(),
            name: "x".into(),
            message: "m".into(),
        };
        assert_eq!(
            &Frame::control(0, &failed).payload[..],
            br#"{"type":"rename_worktree_failed","path":"/r/w","name":"x","message":"m"}"#
        );
        let failed = Control::RemoveWorktreeFailed {
            path: "/r/w".into(),
            message: "m".into(),
        };
        assert_eq!(
            &Frame::control(0, &failed).payload[..],
            br#"{"type":"remove_worktree_failed","path":"/r/w","message":"m"}"#
        );
    }

    #[test]
    fn review_messages_are_tagged_json() {
        let create = Control::CreateReview {
            path: "/r/w".into(),
        };
        assert_eq!(
            &Frame::control(0, &create).payload[..],
            br#"{"type":"create_review","path":"/r/w"}"#
        );
        let bring = Control::BringBack {
            path: "/r/v".into(),
            into: "b".into(),
            base: "cd".into(),
            tip: "ab".into(),
        };
        assert_eq!(
            &Frame::control(0, &bring).payload[..],
            br#"{"type":"bring_back","path":"/r/v","into":"b","base":"cd","tip":"ab"}"#
        );
        let plan = Control::BringBackPlan {
            path: "/r/v".into(),
            plan: Some(ReviewPlan {
                reviewed: "/r/w".into(),
                into: "b".into(),
                base: "cd".into(),
                branch: "review-w".into(),
                tip: "ab".into(),
                commits: vec![ReviewCommit {
                    id: "ab".into(),
                    summary: "fix".into(),
                }],
                total: 1,
                fast_forward: true,
            }),
            error: None,
        };
        assert_eq!(
            &Frame::control(0, &plan).payload[..],
            br#"{"type":"bring_back_plan","path":"/r/v","plan":{"reviewed":"/r/w","into":"b","base":"cd","branch":"review-w","tip":"ab","commits":[{"id":"ab","summary":"fix"}],"total":1,"fast_forward":true},"error":null}"#
        );
        assert_eq!(Frame::control(0, &plan).to_control().unwrap(), plan);
        let discard = Control::DiscardReview {
            path: "/r/v".into(),
            force: false,
        };
        assert_eq!(
            &Frame::control(0, &discard).payload[..],
            br#"{"type":"discard_review","path":"/r/v","force":false}"#
        );
        // A worktree from a service before reviews is none.
        let old = br#"{"id":"/r","name":"r","path":"/r","branch":null,"main":true,"claude":false,"status":null}"#;
        let worktree: Worktree = serde_json::from_slice(old).unwrap();
        assert_eq!(worktree.review_of, None);
    }

    #[test]
    fn open_file_messages_are_tagged_json() {
        let answer = |since_seen| Control::File {
            worktree: "/r".into(),
            path: "a".into(),
            content: Some("x".into()),
            base: None,
            version: Some("v".into()),
            binary: false,
            too_large: false,
            error: None,
            media: None,
            external: false,
            base_version: None,
            since_seen,
        };
        let file = answer(None);
        assert_eq!(
            &Frame::control(0, &file).payload[..],
            br#"{"type":"file","worktree":"/r","path":"a","content":"x","base":null,"version":"v","binary":false,"too_large":false,"error":null,"media":null,"external":false}"#
        );
        // Without `media` and `external` (an older service), none.
        let old = br#"{"type":"file","worktree":"/r","path":"a","content":"x","base":null,"version":"v","binary":false,"too_large":false,"error":null}"#;
        let old = Frame {
            kind: FrameType::Control,
            channel: 0,
            payload: Bytes::from_static(old),
        };
        assert_eq!(old.to_control().unwrap(), file);
        let open = Control::OpenFile {
            worktree: "/r".into(),
            path: "a".into(),
            base: DiffBase::Head,
            since_seen: false,
        };
        assert_eq!(
            &Frame::control(0, &open).payload[..],
            br#"{"type":"open_file","worktree":"/r","path":"a","base":"head"}"#
        );
        assert_eq!(Frame::control(0, &open).to_control().unwrap(), open);
        // Since it was marked seen (37.12), asked and answered; left out above.
        let since = Control::OpenFile {
            worktree: "/r".into(),
            path: "a".into(),
            base: DiffBase::Head,
            since_seen: true,
        };
        let frame = Frame::control(0, &since);
        assert!(
            frame
                .payload
                .ends_with(br#","base":"head","since_seen":true}"#)
        );
        assert_eq!(frame.to_control().unwrap(), since);
        for kept in [true, false] {
            let answer = answer(Some(kept));
            let frame = Frame::control(0, &answer);
            let end = format!(r#","external":false,"since_seen":{kept}}}"#);
            assert!(frame.payload.ends_with(end.as_bytes()));
            assert_eq!(frame.to_control().unwrap(), answer);
        }
    }

    #[test]
    fn table_messages_are_tagged_json() {
        let open = Control::OpenTable {
            worktree: "/r".into(),
            path: "a.csv".into(),
        };
        assert_eq!(
            &Frame::control(0, &open).payload[..],
            br#"{"type":"open_table","worktree":"/r","path":"a.csv"}"#
        );
        assert_eq!(Frame::control(0, &open).to_control().unwrap(), open);
        let table = Control::Table {
            worktree: "/r".into(),
            path: "a.csv".into(),
            sheets: vec![Sheet {
                name: String::new(),
                rows: vec![vec!["a".into(), "b".into()], vec!["1".into()]],
                total: 3,
                partial: false,
            }],
            error: None,
        };
        assert_eq!(
            &Frame::control(0, &table).payload[..],
            br#"{"type":"table","worktree":"/r","path":"a.csv","sheets":[{"name":"","rows":[["a","b"],["1"]],"total":3,"partial":false}],"error":null}"#
        );
        assert_eq!(Frame::control(0, &table).to_control().unwrap(), table);
    }

    #[test]
    fn table_edits_are_tagged_json() {
        let set = TableEdit::SetCell {
            row: 1,
            column: 2,
            value: "x".into(),
        };
        let edit = Control::EditTable {
            worktree: "/r".into(),
            path: "a.csv".into(),
            content: "a\n".into(),
            edit: Some(set),
        };
        assert_eq!(
            &Frame::control(0, &edit).payload[..],
            br#"{"type":"edit_table","worktree":"/r","path":"a.csv","content":"a\n","edit":{"op":"set_cell","row":1,"column":2,"value":"x"}}"#
        );
        assert_eq!(Frame::control(0, &edit).to_control().unwrap(), edit);
        for (edit, json) in [
            (
                TableEdit::InsertRow { at: 1 },
                r#"{"op":"insert_row","at":1}"#,
            ),
            (
                TableEdit::RemoveRow { at: 1 },
                r#"{"op":"remove_row","at":1}"#,
            ),
            (
                TableEdit::InsertColumn { at: 1 },
                r#"{"op":"insert_column","at":1}"#,
            ),
            (
                TableEdit::RemoveColumn { at: 1 },
                r#"{"op":"remove_column","at":1}"#,
            ),
        ] {
            assert_eq!(serde_json::to_string(&edit).unwrap(), json);
        }
        let edited = Control::TableEdited {
            worktree: "/r".into(),
            path: "a.csv".into(),
            content: None,
            sheet: None,
            error: Some("no".into()),
        };
        assert_eq!(
            &Frame::control(0, &edited).payload[..],
            br#"{"type":"table_edited","worktree":"/r","path":"a.csv","content":null,"sheet":null,"error":"no"}"#
        );
        assert_eq!(Frame::control(0, &edited).to_control().unwrap(), edited);
    }

    #[test]
    fn save_and_editor_messages_are_tagged_json() {
        let save = Control::SaveFile {
            worktree: "/r".into(),
            path: "a".into(),
            content: "x".into(),
            version: None,
        };
        assert_eq!(
            &Frame::control(0, &save).payload[..],
            br#"{"type":"save_file","worktree":"/r","path":"a","content":"x","version":null}"#
        );
        let failed = Control::SaveFailed {
            worktree: "/r".into(),
            path: "a".into(),
            error: SaveError::TooLarge,
            message: "m".into(),
        };
        assert_eq!(
            &Frame::control(0, &failed).payload[..],
            br#"{"type":"save_failed","worktree":"/r","path":"a","error":"too_large","message":"m"}"#
        );
        let target = Control::EditorTarget {
            worktree: "/r".into(),
            path: "a".into(),
            reveal: true,
            windows_path: Some("w".into()),
            error: None,
        };
        assert_eq!(
            &Frame::control(0, &target).payload[..],
            br#"{"type":"editor_target","worktree":"/r","path":"a","reveal":true,"windows_path":"w","error":null}"#
        );
        // Without `reveal` the app asks to open.
        let asked = |reveal| Control::OpenInEditor {
            worktree: "/r".into(),
            path: "a".into(),
            reveal,
        };
        let open = br#"{"type":"open_in_editor","worktree":"/r","path":"a"}"#;
        let reveal = br#"{"type":"open_in_editor","worktree":"/r","path":"a","reveal":true}"#;
        assert_eq!(
            serde_json::from_slice::<Control>(open).unwrap(),
            asked(false)
        );
        assert_eq!(
            serde_json::from_slice::<Control>(reveal).unwrap(),
            asked(true)
        );
        assert_eq!(&Frame::control(0, &asked(true)).payload[..], &reveal[..]);
    }

    #[test]
    fn create_rename_and_move_messages_are_tagged_json() {
        let create = Control::CreateFile {
            worktree: "/r".into(),
            folder: "d".into(),
            name: "a".into(),
        };
        assert_eq!(
            &Frame::control(0, &create).payload[..],
            br#"{"type":"create_file","worktree":"/r","folder":"d","name":"a"}"#
        );
        let created = Control::FileCreated {
            worktree: "/r".into(),
            path: "d/a".into(),
        };
        assert_eq!(
            &Frame::control(0, &created).payload[..],
            br#"{"type":"file_created","worktree":"/r","path":"d/a"}"#
        );
        let rename = Control::RenameFile {
            worktree: "/r".into(),
            path: "d/a".into(),
            name: "b".into(),
        };
        assert_eq!(
            &Frame::control(0, &rename).payload[..],
            br#"{"type":"rename_file","worktree":"/r","path":"d/a","name":"b"}"#
        );
        let renamed = Control::FileRenamed {
            worktree: "/r".into(),
            path: "d/a".into(),
            to: "d/b".into(),
        };
        assert_eq!(
            &Frame::control(0, &renamed).payload[..],
            br#"{"type":"file_renamed","worktree":"/r","path":"d/a","to":"d/b"}"#
        );
        let failed = Control::FileOpFailed {
            worktree: "/r".into(),
            message: "m".into(),
        };
        assert_eq!(
            &Frame::control(0, &failed).payload[..],
            br#"{"type":"file_op_failed","worktree":"/r","message":"m"}"#
        );
        let moving = Control::MoveFile {
            worktree: "/r".into(),
            path: "d/a".into(),
            folder: "e".into(),
        };
        assert_eq!(
            &Frame::control(0, &moving).payload[..],
            br#"{"type":"move_file","worktree":"/r","path":"d/a","folder":"e"}"#
        );
        let folder = Control::CreateFolder {
            worktree: "/r".into(),
            folder: "d".into(),
            name: "e".into(),
        };
        assert_eq!(
            &Frame::control(0, &folder).payload[..],
            br#"{"type":"create_folder","worktree":"/r","folder":"d","name":"e"}"#
        );
        let created = Control::FolderCreated {
            worktree: "/r".into(),
            path: "d/e".into(),
        };
        assert_eq!(
            &Frame::control(0, &created).payload[..],
            br#"{"type":"folder_created","worktree":"/r","path":"d/e"}"#
        );
        let delete = Control::DeleteFile {
            worktree: "/r".into(),
            path: "d/e".into(),
        };
        assert_eq!(
            &Frame::control(0, &delete).payload[..],
            br#"{"type":"delete_file","worktree":"/r","path":"d/e"}"#
        );
        let deleted = Control::FileDeleted {
            worktree: "/r".into(),
            path: "d/e".into(),
        };
        assert_eq!(
            &Frame::control(0, &deleted).payload[..],
            br#"{"type":"file_deleted","worktree":"/r","path":"d/e"}"#
        );
    }

    #[test]
    fn project_scripts_read_partial_and_write_whole() {
        let read: ProjectSettings =
            serde_json::from_str(r#"{"scripts":{"run":[{"name":"dev","command":"bun dev"}]}}"#)
                .unwrap();
        let scripts = ProjectScripts {
            setup: None,
            run: vec![RunScript {
                name: "dev".into(),
                command: "bun dev".into(),
            }],
            archive: None,
        };
        let project = ProjectSettings {
            scripts,
            code: None,
            code_languages: BTreeMap::new(),
        };
        assert_eq!(read, project);
        assert_eq!(
            serde_json::to_string(&read).unwrap(),
            r#"{"scripts":{"setup":null,"run":[{"name":"dev","command":"bun dev"}],"archive":null},"code":null}"#
        );
    }

    #[test]
    fn a_languages_answer_in_a_project_and_what_a_newer_hive_wrote_are_kept() {
        let text = r#"{"code":true,"code_languages":{"go":{"once":1},"python":false,"rust":true}}"#;
        let read: ProjectSettings = serde_json::from_str(text).unwrap();
        assert_eq!(read.answer("rust"), Some(true));
        assert_eq!(read.answer("python"), Some(false));
        // Not a yes nor a no: no answer, and written back as it was.
        assert_eq!(read.answer("go"), None);
        assert_eq!(read.answer("deno"), None);
        // The one answer for every language stands where there is no other.
        let before = ["rust", "python", "go", "deno"].map(|language| read.before(language));
        assert_eq!(before, [false, false, true, true]);
        assert!(!ProjectSettings::default().before("deno"));
        // Or kept by name, once that one is gone: no yes of the language's own.
        let kept = r#"{"code_languages":{"rust":"before","go":"after"}}"#;
        let mut kept: ProjectSettings = serde_json::from_str(kept).unwrap();
        assert_eq!((kept.answer("rust"), kept.before("rust")), (None, true));
        assert!(!kept.before("go") && !kept.before("deno"));
        kept.code = Some(false);
        assert!(!kept.before("rust"));
        let written = serde_json::to_value(&read).unwrap();
        let asked: serde_json::Value = serde_json::from_str(text).unwrap();
        assert_eq!(written["code_languages"], asked["code_languages"]);
        // The refusal of a whole project wins over everything.
        let refused = ProjectSettings {
            code: Some(false),
            ..read
        };
        assert_eq!(refused.answer("rust"), Some(false));
        assert_eq!(refused.answer("deno"), Some(false));
        assert!(!refused.before("deno"));
    }

    #[test]
    fn an_older_apps_answer_names_no_language_and_an_older_status_has_no_help() {
        let trust = r#"{"type":"trust_project","project":"/r","allowed":true}"#;
        assert_eq!(
            serde_json::from_str::<Control>(trust).unwrap(),
            Control::TrustProject {
                project: "/r".into(),
                language: None,
                allowed: true
            }
        );
        let status = r#"{"type":"code_status","worktree":"/r","project":"/r","path":null,"language":"rust","state":"ready","message":null,"progress":null}"#;
        let read = serde_json::from_str::<Control>(status).unwrap();
        assert!(matches!(read, Control::CodeStatus { help: None, .. }));
    }

    #[test]
    fn scripts_messages_are_tagged_json() {
        let list = Control::ListScripts { path: "/r".into() };
        assert_eq!(
            &Frame::control(0, &list).payload[..],
            br#"{"type":"list_scripts","path":"/r"}"#
        );
        assert_eq!(Frame::control(0, &list).to_control().unwrap(), list);
        let script = |source| Script {
            name: "dev".into(),
            command: "bun run dev".into(),
            source,
        };
        let scripts = Control::Scripts {
            path: "/r".into(),
            scripts: [
                ScriptSource::Settings,
                ScriptSource::PackageJson,
                ScriptSource::Taskfile,
                ScriptSource::Makefile,
            ]
            .map(script)
            .into(),
            problems: vec!["Makefile: too large".into()],
            port: Some(20_000),
        };
        let json = r#"{"type":"scripts","path":"/r","scripts":[{"name":"dev","command":"bun run dev","source":"settings"},{"name":"dev","command":"bun run dev","source":"package_json"},{"name":"dev","command":"bun run dev","source":"taskfile"},{"name":"dev","command":"bun run dev","source":"makefile"}],"problems":["Makefile: too large"],"port":20000}"#;
        assert_eq!(&Frame::control(0, &scripts).payload[..], json.as_bytes());
        assert_eq!(Frame::control(0, &scripts).to_control().unwrap(), scripts);
    }

    #[test]
    fn settings_messages_are_tagged_json_with_defaults_for_missing_keys() {
        let get = Frame::control(0, &Control::GetSettings);
        assert_eq!(&get.payload[..], br#"{"type":"get_settings"}"#);
        let resync = Frame::control(0, &Control::Resync);
        assert_eq!(&resync.payload[..], br#"{"type":"resync"}"#);
        let settings = Control::Settings {
            settings: Settings::default(),
            problems: vec!["p".into()],
        };
        assert_eq!(
            &Frame::control(0, &settings).payload[..],
            br#"{"type":"settings","settings":{"terminal":{"font_family":null,"font_size":null,"scrollback":5000,"cursor_style":"block","cursor_blink":false,"copy_on_select":false,"option_as_meta":"off","screen_reader":false,"shell":"default"},"appearance":{"theme":"one-dark","dark_theme":"one-dark","light_theme":"one-light","diff_colors":"standard"},"notifications":{"volume":100,"bounce":true,"menu_bar":true,"command_secs":10,"away_minutes":10},"agents":{"silence_secs":5,"long_command_mins":20,"confirm_close":true,"keep_awake":true,"prompt_in_hive":true,"alert_rules":[]},"worktrees":{"default_base":null},"projects":{},"claude":{"accounts":[],"default_name":"Default","share_sessions":false,"share_instructions":true},"gh":{"config_dirs":[]},"remote":{"hosts":[],"keep_minutes":1440,"joined":[]},"keymap":{},"code":{"max_servers":4,"memory_mib":3072,"idle_minutes":10,"off":[],"diagnostics_off":[],"servers":[]},"layout":[]},"problems":["p"]}"#
        );
        let partial: Control = serde_json::from_str(
            r#"{"type":"set_settings","settings":{"terminal":{"cursor_style":"bar","shell":"git_bash"},"appearance":{"theme":"dusk","light_theme":"paper","diff_colors":"color-blind"},"projects":{"/r":{"later":1}},"claude":{"accounts":[{"name":"Work","config_dir":"/w"}],"account":"/w"},"keymap":{"palette":"Cmd+K","comment":3},"unknown":1}}"#,
        )
        .unwrap();
        let mut expected = Settings::default();
        expected.claude.accounts.push(Account {
            name: "Work".into(),
            config_dir: "/w".into(),
            hive_folder: false,
        });
        expected.terminal.cursor_style = CursorStyle::Bar;
        expected.terminal.shell = TerminalShell::GitBash;
        expected.appearance.theme = "dusk".into();
        expected.appearance.light_theme = "paper".into();
        expected.appearance.diff_colors = DiffColors::ColorBlind;
        expected.keymap = keymap::Keymap(serde_json::json!({"palette": "Cmd+K", "comment": 3}));
        expected
            .projects
            .insert("/r".into(), ProjectSettings::default());
        assert_eq!(partial, Control::SetSettings { settings: expected });
        let create = r#"{"type":"create_account","name":"Work"}"#;
        assert_eq!(
            serde_json::from_str::<Control>(create).unwrap(),
            Control::CreateAccount {
                name: "Work".into()
            }
        );
        let list = r#"{"type":"list_uninstall","keep_data":true,"accounts":false,"app":null}"#;
        assert_eq!(
            serde_json::from_str::<Control>(list).unwrap(),
            Control::ListUninstall {
                keep_data: true,
                accounts: false,
                app: None
            }
        );
        let uninstall = r#"{"type":"uninstall","keep_data":false,"accounts":true,"app":"/A.app"}"#;
        assert_eq!(
            serde_json::from_str::<Control>(uninstall).unwrap(),
            Control::Uninstall {
                keep_data: false,
                accounts: true,
                app: Some("/A.app".into())
            }
        );
        let listed = Control::UninstallList {
            keep_data: false,
            accounts: false,
            items: vec![UninstallItem {
                path: "/h/.hive/bin".into(),
                kind: UninstallKind::Program,
            }],
            account_folders: vec!["/h/.hive/accounts/work".into()],
        };
        assert_eq!(
            &Frame::control(0, &listed).payload[..],
            br#"{"type":"uninstall_list","keep_data":false,"accounts":false,"items":[{"path":"/h/.hive/bin","kind":"program"}],"account_folders":["/h/.hive/accounts/work"]}"#
        );
        let done = Control::Uninstalled {
            failed: vec![UninstallFailure {
                path: "/p".into(),
                error: "e".into(),
            }],
        };
        assert_eq!(
            &Frame::control(0, &done).payload[..],
            br#"{"type":"uninstalled","failed":[{"path":"/p","error":"e"}]}"#
        );
        let remove = r#"{"type":"remove_account","config_dir":"/w","delete_folder":true}"#;
        assert_eq!(
            serde_json::from_str::<Control>(remove).unwrap(),
            Control::RemoveAccount {
                config_dir: "/w".into(),
                delete_folder: true
            }
        );
        assert_eq!(
            serde_json::from_str::<DiffColors>(r#""standard""#).unwrap(),
            DiffColors::Standard
        );
        // Only the two names: any other value is refused.
        for refused in [r#""color_blind""#, r#""colour-blind""#, r#""""#, "1"] {
            assert!(
                serde_json::from_str::<DiffColors>(refused).is_err(),
                "{refused}"
            );
        }
        let failed = Control::SettingsFailed {
            message: "m".into(),
        };
        assert_eq!(
            &Frame::control(0, &failed).payload[..],
            br#"{"type":"settings_failed","message":"m"}"#
        );
        assert_eq!(
            &Frame::control(0, &Control::OpenSettingsFile).payload[..],
            br#"{"type":"open_settings_file"}"#
        );
        assert_eq!(
            &Frame::control(0, &Control::GetDiagnostics).payload[..],
            br#"{"type":"get_diagnostics"}"#
        );
        let diagnostics = Control::Diagnostics {
            settings_file: "/c/settings.json".into(),
            wrapper: "/d/bin/claude".into(),
            claude: None,
            git_error: Some("no tools".into()),
        };
        assert_eq!(
            &Frame::control(0, &diagnostics).payload[..],
            br#"{"type":"diagnostics","settings_file":"/c/settings.json","wrapper":"/d/bin/claude","claude":null,"git_error":"no tools"}"#
        );
        assert_eq!(
            &Frame::control(0, &Control::GetShared).payload[..],
            br#"{"type":"get_shared"}"#
        );
        assert_eq!(
            &Frame::control(0, &Control::OpenShared).payload[..],
            br#"{"type":"open_shared"}"#
        );
        let shared = Control::Shared {
            folder: "/d/shared".into(),
            plugin: "hive-shared".into(),
            skills: vec!["review".into()],
            agents: vec![],
            commands: vec!["about".into()],
            mcp_servers: vec!["db".into()],
            error: None,
            instructions: vec![AccountInstructions {
                config_dir: "/w".into(),
                state: InstructionsState::Without,
                error: Some("e".into()),
            }],
        };
        assert_eq!(
            &Frame::control(0, &shared).payload[..],
            br#"{"type":"shared","folder":"/d/shared","plugin":"hive-shared","skills":["review"],"agents":[],"commands":["about"],"mcp_servers":["db"],"error":null,"instructions":[{"config_dir":"/w","state":"without","error":"e"}]}"#
        );
        for (state, json) in [
            (InstructionsState::Imported, "imported"),
            (InstructionsState::Missing, "missing"),
            (InstructionsState::Without, "without"),
            (InstructionsState::Link, "link"),
            (InstructionsState::Unreadable, "unreadable"),
        ] {
            assert_eq!(serde_json::to_value(state).unwrap(), json);
        }
        // A service before 33.22 sends no `instructions`.
        let old = r#"{"type":"shared","folder":"/d","plugin":"p","skills":[],"agents":[],"commands":[],"mcp_servers":[],"error":null}"#;
        let before = Control::Shared {
            folder: "/d".into(),
            plugin: "p".into(),
            skills: vec![],
            agents: vec![],
            commands: vec![],
            mcp_servers: vec![],
            error: None,
            instructions: vec![],
        };
        assert_eq!(serde_json::from_str::<Control>(old).unwrap(), before);
        let import = Control::ImportInstructions {
            config_dir: "/w".into(),
        };
        assert_eq!(
            &Frame::control(0, &import).payload[..],
            br#"{"type":"import_instructions","config_dir":"/w"}"#
        );
        let underline: CursorStyle = serde_json::from_str(r#""underline""#).unwrap();
        assert_eq!(underline, CursorStyle::Underline);
    }

    #[test]
    fn option_as_meta_reads_the_old_booleans_and_refuses_other_values() {
        let read = |json: &str| serde_json::from_str::<OptionAsMeta>(json);
        assert_eq!(read("true").unwrap(), OptionAsMeta::Both);
        assert_eq!(read("false").unwrap(), OptionAsMeta::Off);
        for (json, side) in [
            (r#""off""#, OptionAsMeta::Off),
            (r#""left""#, OptionAsMeta::Left),
            (r#""right""#, OptionAsMeta::Right),
            (r#""both""#, OptionAsMeta::Both),
        ] {
            assert_eq!(read(json).unwrap(), side);
            assert_eq!(serde_json::to_string(&side).unwrap(), json);
        }
        for bad in [r#""up""#, "1", "null", r#""Left""#] {
            assert!(read(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn terminal_frame_is_not_control() {
        assert!(matches!(
            Frame::terminal(1, "x").to_control(),
            Err(FrameError::NotControl)
        ));
    }

    #[test]
    fn invalid_control_json_is_an_error() {
        let frame = Frame {
            kind: FrameType::Control,
            channel: 0,
            payload: Bytes::from_static(b"{"),
        };
        assert!(matches!(frame.to_control(), Err(FrameError::Json(_))));
    }

    #[test]
    fn partial_frames_wait_for_more_bytes() {
        let full = encode(Frame::terminal(7, &b"hello"[..]));
        for cut in 0..full.len() {
            let mut buf = BytesMut::from(&full[..cut]);
            assert_eq!(FrameCodec.decode(&mut buf).unwrap(), None, "cut at {cut}");
            assert_eq!(buf.len(), cut, "partial input must not be consumed");
        }
    }

    #[test]
    fn two_frames_in_one_buffer_decode_in_order() {
        let mut buf = encode(Frame::terminal(1, "a"));
        buf.extend_from_slice(&encode(Frame::terminal(2, "b")));
        assert_eq!(
            FrameCodec.decode(&mut buf).unwrap(),
            Some(Frame::terminal(1, "a"))
        );
        assert_eq!(
            FrameCodec.decode(&mut buf).unwrap(),
            Some(Frame::terminal(2, "b"))
        );
        assert_eq!(FrameCodec.decode(&mut buf).unwrap(), None);
    }

    #[test]
    fn zero_length_payload_is_a_valid_frame() {
        let mut buf = encode(Frame::terminal(9, Bytes::new()));
        assert_eq!(buf.len(), HEADER_LEN);
        assert_eq!(
            FrameCodec.decode(&mut buf).unwrap(),
            Some(Frame::terminal(9, Bytes::new()))
        );
    }

    #[test]
    fn payload_at_the_limit_is_accepted() {
        let frame = Frame::terminal(1, vec![0; MAX_PAYLOAD]);
        let mut buf = encode(frame.clone());
        assert_eq!(FrameCodec.decode(&mut buf).unwrap(), Some(frame));
    }

    #[test]
    fn oversized_length_is_rejected_before_buffering() {
        let mut buf = BytesMut::from(&[1, 0, 0, 0, 1][..]);
        buf.put_u32(MAX_PAYLOAD as u32 + 1);
        let err = FrameCodec.decode(&mut buf).unwrap_err();
        assert!(matches!(err, FrameError::Oversized(n) if n == MAX_PAYLOAD + 1));
    }

    #[test]
    fn oversized_payload_is_not_encoded() {
        let mut buf = BytesMut::new();
        let err = FrameCodec
            .encode(Frame::terminal(1, vec![0; MAX_PAYLOAD + 1]), &mut buf)
            .unwrap_err();
        assert!(matches!(err, FrameError::Oversized(n) if n == MAX_PAYLOAD + 1));
        assert!(buf.is_empty());
    }

    #[test]
    fn unknown_type_is_rejected() {
        let mut buf = BytesMut::from(&[3, 0, 0, 0, 1, 0, 0, 0, 0][..]);
        assert!(matches!(
            FrameCodec.decode(&mut buf),
            Err(FrameError::UnknownType(3))
        ));
    }

    #[test]
    fn the_subagent_conversation_messages_are_gone() {
        // 9.35: no subagent conversation (6.10) is followed any more.
        for kind in [
            "watch_transcript",
            "unwatch_transcript",
            "transcript",
            "transcript_appended",
        ] {
            let json = format!(r#"{{"type":"{kind}","agent":"s","subagent":"a","entries":[]}}"#);
            let frame = Frame {
                kind: FrameType::Control,
                channel: 0,
                payload: json.into_bytes().into(),
            };
            assert!(frame.to_control().is_err(), "{kind}");
        }
    }

    #[test]
    fn errors_have_readable_messages() {
        assert_eq!(
            FrameError::Oversized(5).to_string(),
            format!("frame payload of 5 bytes exceeds the limit of {MAX_PAYLOAD} bytes")
        );
        assert_eq!(
            FrameError::UnknownType(7).to_string(),
            "unknown frame type 7"
        );
    }

    #[test]
    fn a_list_says_when_the_repository_has_no_remote_on_the_host() {
        // 36.5: a field of its own, sent only when true; an older service's list has none.
        let error = Some("No remote of this repository is on github.com".to_owned());
        let lists = |no_remote: bool| {
            [
                Control::Pulls {
                    project: "/r".into(),
                    repo: None,
                    mine: vec![],
                    review: vec![],
                    fetched_ms: 1,
                    error: error.clone(),
                    no_remote,
                },
                Control::Runs {
                    project: "/r".into(),
                    branch: None,
                    runs: vec![],
                    fetched_ms: 1,
                    error: error.clone(),
                    no_remote,
                },
            ]
        };
        for no_remote in [true, false] {
            for list in lists(no_remote) {
                let json = serde_json::to_value(&list).unwrap();
                let sent = no_remote.then_some(serde_json::Value::Bool(true));
                assert_eq!(json.get("no_remote"), sent.as_ref());
                assert_eq!(serde_json::from_value::<Control>(json).unwrap(), list);
            }
        }
    }

    #[test]
    fn pull_request_messages_have_their_wire_shape() {
        let summary = PullSummary {
            number: 7,
            title: "T".into(),
            url: "https://github.com/o/r/pull/7".into(),
            state: PullState::Draft,
            branch: "b".into(),
            base: "main".into(),
            author: "me".into(),
            review: Some(ReviewDecision::ChangesRequested),
            checks: Some(CheckState::Running),
            updated_at: "2026-09-25T08:18:47Z".into(),
            worktree: None,
            fork: false,
        };
        let pulls = Control::Pulls {
            project: "/r".into(),
            repo: Some(PullRepo {
                name: "o/r".into(),
                url: "https://github.com/o/r".into(),
                merge_methods: vec![MergeMethod::Squash],
                default_merge: None,
            }),
            mine: vec![summary.clone()],
            review: vec![],
            fetched_ms: 1,
            error: None,
            no_remote: false,
        };
        assert_eq!(
            serde_json::to_string(&pulls).unwrap(),
            r#"{"type":"pulls","project":"/r","repo":{"name":"o/r","url":"https://github.com/o/r","merge_methods":["squash"],"default_merge":null},"mine":[{"number":7,"title":"T","url":"https://github.com/o/r/pull/7","state":"draft","branch":"b","base":"main","author":"me","review":"changes_requested","checks":"running","updated_at":"2026-09-25T08:18:47Z","worktree":null}],"review":[],"fetched_ms":1,"error":null}"#
        );
        let ended = Control::PullEnded {
            project: "/r".into(),
            worktree: "/r/w".into(),
            number: 7,
            title: "T".into(),
            state: PullState::Closed,
        };
        assert_eq!(
            serde_json::to_string(&ended).unwrap(),
            r#"{"type":"pull_ended","project":"/r","worktree":"/r/w","number":7,"title":"T","state":"closed"}"#
        );
        let merge: Control = serde_json::from_str(
            r#"{"type":"act_on_pull","project":"/r","number":7,"action":{"kind":"merge","method":"rebase","head":"abc"}}"#,
        )
        .unwrap();
        let action = PullAction::Merge {
            method: MergeMethod::Rebase,
            head: "abc".into(),
        };
        let project = "/r".to_owned();
        assert_eq!(
            merge,
            Control::ActOnPull {
                project: project.clone(),
                number: 7,
                action
            }
        );
        let detail = Control::Pull {
            project,
            number: 7,
            pull: Some(PullDetail {
                summary: summary.clone(),
                body: "b".into(),
                head: "abc".into(),
                additions: 1,
                deletions: 2,
                conflicts: true,
                notes: vec![PullNote {
                    author: "a".into(),
                    body: "n".into(),
                    at: "t".into(),
                    review: Some(ReviewState::Approved),
                }],
                checks: vec![PullCheck {
                    name: "c".into(),
                    workflow: None,
                    state: CheckState::Skipped,
                    url: None,
                    run: Some(3),
                }],
                files: vec![PullFile {
                    path: "f".into(),
                    additions: 3,
                    deletions: 4,
                }],
            }),
            error: None,
        };
        let json = serde_json::to_string(&detail).unwrap();
        let tail = r#""notes":[{"author":"a","body":"n","at":"t","review":"approved"}],"checks":[{"name":"c","workflow":null,"state":"skipped","url":null,"run":3}],"files":[{"path":"f","additions":3,"deletions":4}]"#;
        assert!(json.contains(tail), "{json}");
        let thread = PullThread {
            id: "t".into(),
            path: "f".into(),
            lines: Some(ThreadLines {
                from: 3,
                to: 4,
                old: false,
            }),
            resolved: false,
            outdated: true,
            url: None,
            comments: vec![ThreadComment {
                id: "c".into(),
                author: "a".into(),
                body: "b".into(),
                at: "t".into(),
            }],
            more: 1,
        };
        let ask = Control::QuoteForAgent {
            id: 2,
            quote: Quote::ReviewThread {
                pull: 7,
                thread: thread.clone(),
            },
        };
        let json = serde_json::to_string(&ask).unwrap();
        assert_eq!(
            json,
            r#"{"type":"quote_for_agent","id":2,"quote":{"kind":"review_thread","pull":7,"thread":{"id":"t","path":"f","lines":{"from":3,"to":4,"old":false},"resolved":false,"outdated":true,"url":null,"comments":[{"id":"c","author":"a","body":"b","at":"t"}],"more":1}}}"#
        );
        for msg in [
            detail,
            ask,
            Control::QuoteForAgent {
                id: 3,
                quote: Quote::JobLog {
                    job: "test".into(),
                    workflow: "CI".into(),
                    run: 36,
                    branch: "b".into(),
                    event: "push".into(),
                    url: String::new(),
                    log: "x".into(),
                },
            },
            Control::QuoteForAgent {
                id: 4,
                quote: Quote::CommandOutput {
                    command: Some("ls".into()),
                    exit: Some(-1),
                    output: "x".into(),
                    cut: true,
                },
            },
            Control::QuoteForAgent {
                id: 5,
                quote: Quote::Element {
                    worktree: "/w".into(),
                    picked: element::Picked {
                        page: "http://localhost:20000/".into(),
                        selector: "button#save".into(),
                        matches: 1,
                        text: "Save".into(),
                        hint: Some(element::Hint {
                            component: Some("Save".into()),
                            file: None,
                            line: None,
                            used: true,
                        }),
                    },
                    note: String::new(),
                },
            },
            Control::Quoted {
                id: 3,
                paste: "p".into(),
                error: None,
            },
            Control::ShowQuote {
                id: 5,
                quote: Quote::JobLog {
                    job: "test".into(),
                    workflow: "CI".into(),
                    run: 36,
                    branch: String::new(),
                    event: String::new(),
                    url: String::new(),
                    log: "x".into(),
                },
            },
            Control::QuoteShown {
                id: 5,
                text: "p".into(),
            },
            Control::Pulls {
                project: "/r".into(),
                repo: None,
                mine: vec![],
                review: vec![PullSummary {
                    fork: true,
                    ..summary
                }],
                fetched_ms: 1,
                error: None,
                no_remote: false,
            },
            Control::PullThreads {
                project: "/r".into(),
                number: 7,
                threads: vec![thread],
                more: 0,
                error: None,
            },
            Control::ListPulls {
                project: "/r".into(),
                force: true,
            },
            Control::OpenPull {
                project: "/r".into(),
                number: 1,
            },
            Control::CreatePull {
                worktree: "/r".into(),
                title: "t".into(),
                body: String::new(),
                base: "main".into(),
                draft: false,
                push: Some(PushAt {
                    remote: "origin".into(),
                    merge: "refs/heads/b".into(),
                }),
            },
            Control::PullDone {
                project: "/r".into(),
                number: 1,
                message: "m".into(),
            },
            Control::PullFailed {
                project: "/r".into(),
                number: None,
                message: "m".into(),
            },
            Control::PullEnded {
                project: "/r".into(),
                worktree: "/r/.claude/worktrees/a".into(),
                number: 1,
                title: "t".into(),
                state: PullState::Merged,
            },
        ] {
            assert_eq!(Frame::control(0, &msg).to_control().unwrap(), msg);
        }
        for (action, json) in [
            (PullAction::Ready, r#"{"kind":"ready"}"#),
            (PullAction::Close, r#"{"kind":"close"}"#),
            (PullAction::Checkout, r#"{"kind":"checkout"}"#),
        ] {
            assert_eq!(serde_json::to_string(&action).unwrap(), json);
        }
    }

    #[test]
    fn actions_run_messages_have_their_wire_shape() {
        let summary = RunSummary {
            id: 36,
            number: 2,
            workflow: "ci".into(),
            title: "T".into(),
            branch: "main".into(),
            event: "push".into(),
            state: CheckState::Failing,
            status: "failure".into(),
            url: "https://github.com/o/r/actions/runs/36".into(),
            created_at: "c".into(),
            started_at: "s".into(),
            updated_at: "u".into(),
            worktree: Some("/r".into()),
        };
        let runs = Control::Runs {
            project: "/r".into(),
            branch: Some("main".into()),
            runs: vec![summary.clone()],
            fetched_ms: 1,
            error: None,
            no_remote: false,
        };
        assert_eq!(
            serde_json::to_string(&runs).unwrap(),
            r#"{"type":"runs","project":"/r","branch":"main","runs":[{"id":36,"number":2,"workflow":"ci","title":"T","branch":"main","event":"push","state":"failing","status":"failure","url":"https://github.com/o/r/actions/runs/36","created_at":"c","started_at":"s","updated_at":"u","worktree":"/r"}],"fetched_ms":1,"error":null}"#
        );
        let run = Control::Run {
            project: "/r".into(),
            run: 36,
            detail: Some(RunDetail {
                summary,
                jobs: vec![RunJob {
                    id: 7,
                    name: "test".into(),
                    state: CheckState::Running,
                    status: "in_progress".into(),
                    url: String::new(),
                    started_at: "s".into(),
                    completed_at: "c".into(),
                    steps: vec![RunStep {
                        number: 1,
                        name: "Set up job".into(),
                        state: CheckState::Passing,
                        status: "success".into(),
                    }],
                }],
            }),
            error: None,
        };
        let json = serde_json::to_string(&run).unwrap();
        let jobs = r#""jobs":[{"id":7,"name":"test","state":"running","status":"in_progress","url":"","started_at":"s","completed_at":"c","steps":[{"number":1,"name":"Set up job","state":"passing","status":"success"}]}]"#;
        assert!(json.contains(jobs), "{json}");
        let act: Control = serde_json::from_str(
            r#"{"type":"act_on_run","project":"/r","run":36,"action":{"kind":"rerun","failed":true},"branch":null}"#,
        )
        .unwrap();
        let rerun = Control::ActOnRun {
            project: "/r".into(),
            run: 36,
            action: RunAction::Rerun { failed: true },
            branch: None,
        };
        assert_eq!(act, rerun);
        let cancel = serde_json::to_string(&RunAction::Cancel).unwrap();
        assert_eq!(cancel, r#"{"kind":"cancel"}"#);
        for msg in [
            run,
            rerun,
            Control::ListRuns {
                project: "/r".into(),
                branch: None,
                force: true,
            },
            Control::OpenRun {
                project: "/r".into(),
                run: 36,
            },
            Control::OpenJobLog {
                project: "/r".into(),
                job: 7,
            },
            Control::JobLog {
                project: "/r".into(),
                job: 7,
                log: Some("x".into()),
                error: None,
            },
            Control::RunDone {
                project: "/r".into(),
                run: 36,
                message: "m".into(),
            },
            Control::RunFailed {
                project: "/r".into(),
                run: 36,
                message: "m".into(),
            },
        ] {
            assert_eq!(Frame::control(0, &msg).to_control().unwrap(), msg);
        }
    }

    #[test]
    fn commit_push_and_workflow_messages_round_trip() {
        // An older app's `create_pull` has no `push`.
        let old: Control = serde_json::from_str(
            r#"{"type":"create_pull","worktree":"/r","title":"t","body":"","base":"main","draft":false}"#,
        )
        .unwrap();
        assert!(matches!(old, Control::CreatePull { push: None, .. }));
        let file: ChangedFile = serde_json::from_str(
            r#"{"path":"a","status":"added","old_path":null,"added":null,"removed":null}"#,
        )
        .unwrap();
        assert_eq!(file.staged, None);
        let done = Control::GitDone {
            worktree: "/r".into(),
            action: GitAction::Commit,
            message: "m".into(),
        };
        assert_eq!(
            serde_json::to_string(&done).unwrap(),
            r#"{"type":"git_done","worktree":"/r","action":"commit","message":"m"}"#
        );
        let workflow = Workflow {
            file: "ci.yml".into(),
            name: "ci".into(),
            inputs: vec![WorkflowInput {
                name: "level".into(),
                description: "d".into(),
                required: true,
                default: Some("a".into()),
                kind: "choice".into(),
                options: vec!["a".into(), "b".into()],
            }],
        };
        for msg in [
            done,
            Control::StageFiles {
                worktree: "/r".into(),
                paths: vec!["a".into()],
                staged: true,
            },
            Control::ListHunks {
                worktree: "/r".into(),
                path: "a".into(),
            },
            Control::ApplyHunk {
                worktree: "/r".into(),
                path: "a".into(),
                ask: HunkAsk {
                    action: HunkAction::Unstage,
                    id: 1,
                    version: None,
                    index: "i".into(),
                },
            },
            Control::FileHunks {
                worktree: "/r".into(),
                path: "a".into(),
                version: Some("v".into()),
                index: "i".into(),
                hunks: vec![Hunk {
                    id: 0,
                    line: 3,
                    added: 1,
                    removed: 2,
                    staged: true,
                    whole: false,
                    coarse: false,
                }],
                note: None,
                failed: Some("f".into()),
                save: Some(7),
            },
            Control::Commit {
                worktree: "/r".into(),
                message: "m".into(),
            },
            Control::GetPushTarget {
                worktree: "/r".into(),
            },
            Control::PushTarget {
                worktree: "/r".into(),
                branch: Some("b".into()),
                target: Some("origin/b".into()),
                at: Some(PushAt {
                    remote: "origin".into(),
                    merge: "refs/heads/b".into(),
                }),
                set_upstream: true,
                ahead: None,
                error: None,
            },
            Control::Push {
                worktree: "/r".into(),
                branch: "b".into(),
                at: PushAt {
                    remote: "origin".into(),
                    merge: "refs/heads/b".into(),
                },
            },
            Control::GitFailed {
                worktree: "/r".into(),
                action: GitAction::Push,
                message: "rejected".into(),
            },
            Control::ListWorkflows {
                project: "/r".into(),
                worktree: "/r".into(),
            },
            Control::Workflows {
                project: "/r".into(),
                worktree: "/r".into(),
                workflows: vec![workflow],
                error: None,
            },
            Control::RunWorkflow {
                project: "/r".into(),
                workflow: "ci.yml".into(),
                branch: "main".into(),
                inputs: vec![WorkflowValue {
                    name: "level".into(),
                    value: "b".into(),
                }],
            },
            Control::WorkflowStarted {
                project: "/r".into(),
                branch: "main".into(),
                run: Some(1),
                message: "m".into(),
            },
            Control::WorkflowFailed {
                project: "/r".into(),
                message: "m".into(),
            },
        ] {
            assert_eq!(Frame::control(0, &msg).to_control().unwrap(), msg);
        }
    }
}

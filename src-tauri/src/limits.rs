//! What a remote service may cost the app (26.19, `docs/spike/ssh.md` §8): a remote is someone
//! else's machine, so each of its links has caps the local service's has not. Past one, the
//! link is dropped and the UI told why (`host_link` `disconnected`, kind `limit`); its text is
//! clipped before anything reads it.
//!
//! - **Messages:** at most [`RATE`] control or data frames, and [`RATE_BYTES`] bytes of them, a
//!   second; at most [`ALERTS`] that would show an OS notification in [`ALERT_WINDOW`]. One the
//!   UI takes is read as its type ([`typed`]): a field of another type ends the link, an
//!   unknown one is dropped.
//! - **Lists:** at most [`PROJECTS`] projects, [`SESSIONS`] sessions, [`COMMITS`] commits,
//!   [`COMMENTS`] review comments, [`DIAGNOSTICS`] diagnostics of a file, [`SILENCES`] silenced
//!   spaces, [`HUNKS`] hunks of a file, [`THREADS`] review threads and comments of theirs, [`MOVED`] lines in all of a diff's moved blocks, [`USED`]
//!   worktrees of a usage history and [`MODELS`] models of each, [`CONFLICTS`] others a worktree
//!   conflicts with, or files of one, [`UNCHECKED`] reasons for not comparing it (37.11), and
//!   [`LIST`] items in any other list of a message.
//! - **Terminal output:** at most [`UNACKED`] bytes of one terminal's output the UI has not
//!   acknowledged (9.19), the service stopping at 512 KiB and a read, and [`LINK_UNACKED`] of
//!   all of a link's terminals.
//! - **Queue:** at most [`QUEUE_FRAMES`] frames, or [`QUEUE_BYTES`] bytes, waiting to be written
//!   to a remote that stopped reading them.
//! - **Claude's prompts** (38.11): at most [`PROMPT`] bytes, never cut; the UI keeps at most 32
//!   of a host's.
//! - **Text:** titles, badges, errors and the like ([`CLIPPED`]) cut at [`TEXT`] characters, a
//!   review comment's text ([`CLIPPED_LONG`]) at [`LONG_TEXT`].
//!
//! A frame over `MAX_PAYLOAD` or of an unknown type breaks the stream (the codec), which is
//! retried as a network failure, as before.

use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant};

use hive_protocol::Control;
use serde_json::Value;
use tokio::sync::Notify;

/// The most control and data frames a remote sends in [`RATE_WINDOW`].
pub(crate) const RATE: usize = 1000;
const RATE_WINDOW: Duration = Duration::from_secs(1);
/// The most bytes of control and data frames a remote sends in [`RATE_WINDOW`].
pub(crate) const RATE_BYTES: usize = 16 << 20;
/// The most messages that show an OS notification a remote sends in [`ALERT_WINDOW`].
pub(crate) const ALERTS: usize = 20;
const ALERT_WINDOW: Duration = Duration::from_secs(10);
/// The most projects a remote's `projects` lists.
pub(crate) const PROJECTS: usize = 1000;
/// The most sessions a remote's `sessions` lists (its service sends at most 500).
pub(crate) const SESSIONS: usize = 1000;
/// The most commits a remote's `commits` lists (its service sends at most 500, 27.2).
pub(crate) const COMMITS: usize = 1000;
/// The most review comments a remote's `comments` lists (27.3; its service keeps at most 500
/// a worktree).
pub(crate) const COMMENTS: usize = 1000;
/// The most worktrees a remote's one conflicts with, and the most files of one (37.11; its
/// service compares at most 60 of a project, and names at most 100 files).
pub(crate) const CONFLICTS: usize = 200;
/// The most reasons why a remote's worktree was not compared with others: one of each
/// (`hive_protocol::NotCompared`). The row's tooltip says them all.
pub(crate) const UNCHECKED: usize = 6;
/// The most terminals in a shared service's `terminals` (29.14a).
pub(crate) const TERMINALS: usize = 1000;
/// The most characters of a person's name a remote's `terminals` shows (29.14a: the service's
/// display-name limit, spike §8).
pub(crate) const PERSON: usize = 40;
/// The most characters of a path a remote's `terminals` shows (29.14a).
pub(crate) const PATH: usize = 4096;
/// The most turns, lanes and bars together in a remote's `timeline` (37.8: its service keeps 2,500
/// spans an agent, each a turn or a bar, and no lane without a bar).
pub(crate) const TIMELINE: usize = 5000;
/// The latest a time in it, and the longest a length: a date holds no more than 8.64e15 ms, and a
/// time past it would bring the page down, so neither does the sum of two of them (year 65,000).
pub(crate) const TIME: u64 = 2_000_000_000_000_000;
/// The most characters of a tool's or a subagent's name there (its service keeps 64).
pub(crate) const LANE: usize = 64;
/// The most processes in a remote's `resources` (37.7), all its terminals' and those left behind
/// together (its service sends at most 100 a terminal and 200 left).
pub(crate) const PROCESSES: usize = 10_000;
/// The most processes named under one left behind there (its service names 5).
pub(crate) const BELOW: usize = 5;
/// The most characters of a process's name there (its service keeps 64).
pub(crate) const PROCESS: usize = 64;
/// The columns and rows a shared terminal's size is kept within (29.14a): a watched tab is
/// that size, and a huge one (or none) would bring the page down; 2 columns is xterm's least.
pub(crate) const COLS: (u64, u64) = (2, 1000);
pub(crate) const ROWS: (u64, u64) = (1, 500);
/// A shared terminal's size fields, each with its bounds.
const SIZES: &[(&str, &str, (u64, u64))] = &[
    ("terminals", "cols", COLS),
    ("terminals", "rows", ROWS),
    ("driving", "cols", COLS),
    ("driving", "rows", ROWS),
];
/// The most people a remote's `presence` lists (29.15; its service seats at most 2 apps of the
/// owner's and 8 teammates' (`share::GUESTS`), and keeps at most 64 reconnecting
/// (`presence::GRACE_MOST`)).
pub(crate) const PEOPLE: usize = 128;
/// The most mentions a remote's `mentions` lists (29.17: its service keeps 100 a person).
pub(crate) const MENTIONS: usize = hive_protocol::multiplayer::MENTIONS_MOST;
/// The most spaces a remote's `silences` holds (36.15), a map the list caps do not count; the UI
/// reads them at every change of its state.
pub(crate) const SILENCES: usize = 1000;
/// The most worktrees a remote's `usage_history` lists in all its projects, and models of each
/// (37.10; its service sends no more), so drawing them never stalls the window.
pub(crate) const USED: usize = hive_protocol::USAGE_WORKTREES;
pub(crate) const MODELS: usize = hive_protocol::USAGE_MODELS;
/// The most symbols in a remote's `symbols` (30.4c: its service sends at most 5,000).
pub(crate) const SYMBOLS: usize = hive_protocol::CODE_SYMBOLS;
/// The most diagnostics a remote's `code_diagnostics` lists (30.4b: its service sends at most
/// 500), so drawing them never stalls the window.
pub(crate) const DIAGNOSTICS: usize = hive_protocol::CODE_DIAGNOSTICS;
/// The most lines the blocks of a remote's `moved` add up to (37.16: its service looks at 50,000
/// changed lines, each in one block at most), so marking them never stalls the window.
pub(crate) const MOVED: u64 = 100_000;
/// The most hunks a remote's `file_hunks` lists (37.15: its service tells at most 1000 staged
/// and 1000 not), so drawing their buttons never stalls the window.
pub(crate) const HUNKS: usize = 2000;
/// The most threads and comments of theirs together in a remote's `pull_threads` (38.10: its
/// service sends 100 threads of 20 comments), so drawing them never stalls the window.
pub(crate) const THREADS: usize = 2100;
/// The most bytes of a prompt of Claude's a remote opens (38.11: its service sends no more).
pub(crate) const PROMPT: usize = hive_protocol::PROMPT_LIMIT;
/// The most items of any other list in a remote's message (its service lists at most 50,000
/// files).
pub(crate) const LIST: usize = 50_000;
/// The most bytes of one remote terminal's output the UI has not acknowledged.
pub(crate) const UNACKED: u64 = 16 << 20;
/// The most bytes of all of a remote link's terminals' output the UI has not acknowledged.
pub(crate) const LINK_UNACKED: u64 = 64 << 20;
/// The most frames, and bytes, waiting to be written to a remote.
pub(crate) const QUEUE_FRAMES: usize = 1024;
pub(crate) const QUEUE_BYTES: usize = 64 << 20;
/// The most agents a link keeps as making quitting ask (`Link::at_risk`), and the longest id
/// of one, in bytes: a session id is 36.
pub(crate) const AGENTS: usize = 1024;
pub(crate) const ID: usize = 256;
/// The most characters of a remote's text in [`CLIPPED`] fields.
pub(crate) const TEXT: usize = 1024;
/// The fields of a remote's messages that hold text shown as is (titles, badges, errors), at
/// any depth.
const CLIPPED: &[&str] = &[
    "title", "text", "message", "error", "reason", "activity", "name", "account", "subject",
    "author",
];
/// Fields clipped only in one type's messages: `body` is also a pull request's description.
/// A review comment's lines (27.3) are cut at 200 characters by its service, its author's
/// display name (29.17) at 40, a background command's line and description (28.8) at 1000 and
/// 200; a refused request's type (29.13) is the service's word for it.
const CLIPPED_IN: &[(&str, &str)] = &[
    ("terminal_notification", "body"),
    // What an agent's dialog asks (36.10; its service cuts it at 200 characters).
    ("agent_state", "asks"),
    ("agent_state", "command"),
    ("agent_state", "description"),
    // What an agent or a subagent runs with (36.18; its service keeps 128 bytes).
    ("agent_state", "model"),
    ("agent_usage", "model"),
    // The tool an agent or a subagent looks stuck in (37.6; its service keeps 64 characters).
    ("agent_state", "tool"),
    ("background_finished", "command"),
    ("background_finished", "description"),
    // The name of the owner's own alert rule (37.9; its service keeps 60 characters).
    ("rule_alert", "rule"),
    ("commits", "short"),
    ("comments", "code"),
    ("comments", "before"),
    ("comments", "after"),
    ("comments", "author"),
    ("comments", "author_name"),
    ("not_allowed", "request"),
    ("presence", "display"),
    ("presence", "app"),
    ("drive_asked", "app"),
    ("presence", "worktree"),
    ("presence", "path"),
    ("mentions", "id"),
    ("mentions", "by"),
    ("mentions", "file"),
    // A resume card (36.12; its service keeps 1000 characters of each text; a note is `text`).
    ("resume_card", "prompt"),
    ("resume_card", "answer"),
    ("resume_card", "paths"),
    // A turn's prompt (37.13; its service keeps 200 characters), and why a restore leaves a file.
    ("turns", "prompt"),
    ("turns", "paths"),
    ("restore_plan", "why"),
    // What an archive does not keep and why, how it comes back, and its session's title (38.13;
    // its service keeps 200 names of 1000 characters).
    ("archive_plan", "path"),
    ("archive_plan", "why"),
    ("archive_plan", "notes"),
    ("archive_plan", "session"),
    ("archives", "session"),
    ("archive_restore_plan", "notes"),
    // Why a file has no hunks, and why nothing was done with one (37.15).
    ("file_hunks", "note"),
    ("file_hunks", "failed"),
    // A model and a worktree of the usage history (37.10; a name and an account are `CLIPPED`).
    ("usage_history", "model"),
    ("usage_history", "path"),
    // A language server's progress line (30.2a; its service keeps 120 characters).
    ("code_status", "progress"),
    // Where a program is to be had, and a command to run (38.21d; its own manifests').
    ("code_status", "url"),
    ("code_status", "command"),
    // The word references were asked for (30.3; its service takes 256 bytes).
    ("references", "symbol"),
    // A diagnostic's code (30.4b; its service keeps 100 characters; its message is `message`).
    ("code_diagnostics", "code"),
    // Why there are none (38.21c), which names the version the project's own files give.
    ("code_diagnostics", "hidden"),
];
/// The most characters of a remote's text in [`CLIPPED_LONG`] fields: a review comment's text
/// is at most 4000.
pub(crate) const LONG_TEXT: usize = 4096;
/// The most characters of a remote language server's log (30.2a: its service keeps 64 KiB).
pub(crate) const CODE_LOG: usize = hive_protocol::CODE_LOG_LIMIT;
/// The most bytes of a remote's hover (30.4a: its service sends 32 KiB).
pub(crate) const HOVER: usize = hive_protocol::HOVER_LIMIT;
/// The most matches in all of a remote's `references` files (30.3: its service sends 2,000).
pub(crate) const REFERENCES: usize = hive_protocol::REFERENCES_LIMIT;
/// The most locations a remote's `definition` holds (30.3: its service sends 100).
pub(crate) const DEFINITIONS: usize = hive_protocol::DEFINITIONS_LIMIT;
/// The most items a remote's `completions` holds (31.5: its service sends 200).
pub(crate) const COMPLETIONS: usize = hive_protocol::COMPLETION_ITEMS;
/// The most further edits (an import) of a remote's completion item or its docs (31.5).
pub(crate) const COMPLETION_EDITS: usize = hive_protocol::COMPLETION_EDITS;
/// The most bytes of a text a remote's completion inserts (31.5): longer is no edit its
/// service sends, and a text cut short would be wrong code.
pub(crate) const COMPLETION_TEXT: usize = hive_protocol::COMPLETION_TEXT;
/// The most bytes of a remote's completion docs (31.5: its service sends 32 KiB).
pub(crate) const COMPLETION_DOC: usize = hive_protocol::COMPLETION_DOC_LIMIT;

/// Fields of one type's messages clipped at [`LONG_TEXT`].
const CLIPPED_LONG: &[(&str, &str)] = &[("comments", "body")];
/// People's names of one type's messages (29.14a): without control or bidirectional-override
/// characters, at most [`PERSON`].
const NAMES: &[(&str, &str)] = &[
    ("driving", "driver"),
    ("driving", "driver_name"),
    ("drive_asked", "by"),
    ("drive_asked", "by_name"),
    ("terminals", "opener"),
    ("terminals", "opener_name"),
    ("terminals", "driver"),
    ("terminals", "driver_name"),
];
/// Paths of one type's messages (29.14a), at most [`PATH`].
const PATHS: &[(&str, &str)] = &[
    ("terminals", "cwd"),
    ("terminals", "worktree"),
    ("terminal_paths", "worktree"),
    ("terminal_paths", "path"),
    // A review thread's file (38.10).
    ("pull_threads", "path"),
    // A reference's file and a definition's (30.3).
    ("references", "path"),
    ("definition", "path"),
    // Where the other end of a moved block is (37.16).
    ("moved", "path"),
    ("moved", "old_path"),
    // Where a terminal and a process left behind are (37.7).
    ("resources", "cwd"),
    ("resources", "worktree"),
];

/// Why the link was dropped once its remote stopped reading what the app sends.
pub(crate) const QUEUE_FULL: &str = "stopped reading what the app sends";

/// A count over a time window: it starts again at the first count past the window.
#[derive(Debug, Default)]
struct Window {
    start: Option<Instant>,
    total: usize,
}

impl Window {
    /// Adds `n` at `now` to a window `span` long; the total in it.
    fn add(&mut self, now: Instant, span: Duration, n: usize) -> usize {
        match self.start {
            Some(start) if now.duration_since(start) < span => {
                self.total = self.total.saturating_add(n);
            }
            _ => (self.start, self.total) = (Some(now), n),
        }
        self.total
    }
}

/// Counts a remote's frames, their bytes and its notifications: more than [`RATE`] frames or
/// [`RATE_BYTES`] bytes in a [`RATE_WINDOW`], or more than [`ALERTS`] in an [`ALERT_WINDOW`],
/// is a flood.
#[derive(Debug, Default)]
pub(crate) struct Rate {
    frames: Window,
    bytes: Window,
    alerts: Window,
    /// The mention ids of the link's last `mentions` (29.17, at most [`MENTIONS`]): a list
    /// counts as a notification only with an unread one not among them, as the UI alerts.
    mentions: Vec<String>,
}

impl Rate {
    /// One frame of `len` bytes read at `now`; an error once there were too many.
    pub(crate) fn count(&mut self, now: Instant, len: usize) -> Result<(), String> {
        if self.frames.add(now, RATE_WINDOW, 1) > RATE {
            return Err(format!("sent more than {RATE} messages in a second"));
        }
        if self.bytes.add(now, RATE_WINDOW, len) > RATE_BYTES {
            return Err("sent more than 16 MiB of messages in a second".to_owned());
        }
        Ok(())
    }

    /// `message`, read at `now`, would show an OS notification ([`alerting`]); an error once
    /// there were too many.
    pub(crate) fn alert(&mut self, now: Instant, message: &Value) -> Result<(), String> {
        let n = usize::from(alerting(message) || self.new_mention(message));
        if self.alerts.add(now, ALERT_WINDOW, n) > ALERTS {
            return Err(format!(
                "sent more than {ALERTS} notifications in 10 seconds"
            ));
        }
        Ok(())
    }
}

impl Rate {
    /// Whether `message` is a `mentions` (29.17) with an unread mention the link's last one did
    /// not hold, which the UI alerts on; its ids are kept for the next.
    fn new_mention(&mut self, message: &Value) -> bool {
        if message["type"] != "mentions" {
            return false;
        }
        let items = message["items"].as_array().map_or(&[][..], Vec::as_slice);
        let id = |m: &Value| m["id"].as_str().unwrap_or_default().to_owned();
        let fresh = (items.iter()).any(|m| m["read"] == false && !self.mentions.contains(&id(m)));
        self.mentions = items.iter().take(MENTIONS).map(id).collect();
        fresh
    }
}

/// Whether the UI shows an OS notification for `message` (`src/notify.ts`): a command that
/// finished, a program's notification, a usage alert, or an agent's state, background command
/// (28.8) or rule (37.9) that says `notify`. A `mentions` is counted apart ([`Rate::alert`]).
pub(crate) fn alerting(message: &Value) -> bool {
    let kind = message["type"].as_str().unwrap_or_default();
    let always = ["command_finished", "terminal_notification", "usage_alert"];
    always.contains(&kind) || message["notify"] == true
}

/// A remote's `message` for the UI as its own type would write it (`Control`): a field of
/// another type is an error, an unknown field is dropped. Its `channel` and `host` are kept.
pub(crate) fn typed(message: Value) -> Result<Value, String> {
    let kind = message["type"].as_str().unwrap_or_default().to_owned();
    let (channel, host) = (message["channel"].clone(), message["host"].clone());
    let control = serde_json::from_value::<Control>(message);
    let mut control = control.map_err(|_| format!("sent a {kind} the app cannot read"))?;
    // The people in presence (29.15): only those whose login is one (a name shows when the
    // display name is empty), their display names as `welcome`'s `you`'s, without control or
    // invisible characters, at most 40 (spike §8, app side, point 2).
    // A comment's author and a mention's (29.18): the same, so a teammate's name never shows
    // as another's.
    let shown = crate::remote::shown_name;
    match &mut control {
        // What a dialog asks (36.10) is a line of an agent's own text: cleaned again here.
        // So is the name of the account that stopped it (36.11).
        Control::AgentState { asks, stop, .. } => {
            *asks = asks
                .take()
                .map(|asks| crate::remote::shown_text(&asks, TEXT));
            if let Some(stop) = stop {
                let account = stop.account.take();
                stop.account = account.map(|name| crate::remote::shown_text(&name, TEXT));
            }
        }
        // The name of a rule of the owner's own (37.9).
        Control::RuleAlert { rule, .. } => *rule = crate::remote::shown_text(rule, TEXT),
        // The tools and subagents of a timeline (37.8), as its service cleans them.
        Control::Timeline { timeline, .. } => {
            let clean = |name: &mut String| *name = crate::remote::shown_text(name, LANE);
            let cap = |ms: &mut u64| *ms = TIME.min(*ms);
            cap(&mut timeline.at_ms);
            for turn in &mut timeline.turns {
                cap(&mut turn.start_ms);
                cap(&mut turn.ms);
            }
            if let Some(shown) = &mut timeline.shown {
                cap(&mut shown.ms);
                cap(&mut shown.waited.ms);
                for lane in &mut shown.lanes {
                    lane.name.iter_mut().for_each(clean);
                    cap(&mut lane.total.ms);
                    for bar in &mut lane.bars {
                        cap(&mut bar.start);
                        bar.end.iter_mut().for_each(cap);
                        bar.by.iter_mut().for_each(clean);
                    }
                }
            }
        }
        // A process's name (37.7) says what End ends: cleaned again here, as its opener's.
        Control::Resources {
            terminals, left, ..
        } => {
            for terminal in &mut *terminals {
                terminal.opener = terminal.opener.as_deref().map(shown);
            }
            let open = terminals.iter_mut().flat_map(|t| &mut t.processes);
            for process in open.chain(left.iter_mut().map(|l| &mut l.process)) {
                process.name = crate::remote::shown_text(&process.name, PROCESS);
            }
            for below in left.iter_mut().map(|l| &mut l.below) {
                below.truncate(BELOW);
                for name in below {
                    *name = crate::remote::shown_text(name, PROCESS);
                }
            }
        }
        Control::Presence { people } => {
            people.retain(|person| hive_protocol::check_login(&person.name).is_ok());
            for person in people {
                person.display = shown(&person.display);
            }
        }
        Control::Comments { comments, .. } => {
            for comment in comments {
                comment.author = shown(&comment.author);
                comment.author_name = comment.author_name.as_deref().map(shown);
            }
        }
        Control::Mentions { items } => {
            for mention in items {
                mention.by = shown(&mention.by);
            }
        }
        _ => {}
    }
    let mut typed = serde_json::to_value(control).unwrap_or_default();
    typed["channel"] = channel;
    typed["host"] = host;
    if kind == "not_allowed" {
        let request = typed["request"].as_str().unwrap_or_default();
        typed["request"] = refused(request).into();
    }
    Ok(typed)
}

/// What a remote's `not_allowed` (29.13c) is shown to name: the request's type when it is one
/// (`^[a-z_]{1,64}$`, a message type of the protocol), else "a request", never the remote's own
/// text.
pub(crate) fn refused(request: &str) -> String {
    let word = request.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    // Read as a message of that type with no fields: one that is not a type is an unknown
    // variant; any other refusal is a known type's missing field. Every type is a word of 1 to
    // 64 of these characters, so neither an empty one nor a longer one is known.
    let read = serde_json::from_value::<Control>(serde_json::json!({ "type": request }));
    let known = read.map_or_else(|e| !e.to_string().contains("unknown variant"), |_| true);
    if word && known {
        request.to_owned()
    } else {
        "a request".to_owned()
    }
}

/// The frames a connection's writer has not written yet; capped on a remote's link
/// (`limited`), where going past the cap wakes [`Queue::full`].
#[derive(Debug, Default)]
pub(crate) struct Queue {
    limited: bool,
    frames: AtomicUsize,
    bytes: AtomicUsize,
    /// Woken when a frame did not fit: the link ends ([`QUEUE_FULL`]).
    pub(crate) full: Notify,
}

impl Queue {
    pub(crate) fn new(limited: bool) -> Self {
        Self {
            limited,
            ..Self::default()
        }
    }

    /// A frame of `len` bytes queued; false (and not counted) when it does not fit.
    pub(crate) fn push(&self, len: usize) -> bool {
        let frames = self.frames.fetch_add(1, SeqCst) + 1;
        let bytes = self.bytes.fetch_add(len, SeqCst) + len;
        if self.limited && (frames > QUEUE_FRAMES || bytes > QUEUE_BYTES) {
            self.pop(len);
            self.full.notify_one();
            return false;
        }
        true
    }

    /// A frame of `len` bytes written.
    pub(crate) fn pop(&self, len: usize) {
        self.frames.fetch_sub(1, SeqCst);
        self.bytes.fetch_sub(len, SeqCst);
    }
}

/// Why a remote terminal's output that the UI has not acknowledged, `unacked` bytes of it and
/// `all` of its link's terminals, drops the link: `None` while within [`UNACKED`] and
/// [`LINK_UNACKED`].
pub(crate) fn unacked(unacked: u64, all: u64) -> Option<String> {
    let over = unacked > UNACKED || all > LINK_UNACKED;
    over.then(|| "sent more terminal output than the app could show".to_owned())
}

/// Checks a remote's `usage_history` (37.10): its days, projects, worktrees and models.
fn usage(message: &Value) -> Result<(), String> {
    let list = |of: &Value, name: &str| of[name].as_array().cloned().unwrap_or_default();
    let projects = list(message, "projects");
    let worktrees: Vec<Value> = projects.iter().flat_map(|p| list(p, "worktrees")).collect();
    let rows = projects.iter().chain(&worktrees);
    let models = rows.map(|row| list(row, "models").len()).max();
    let lists = [
        (
            "days",
            list(message, "days").len(),
            hive_protocol::USAGE_DAYS,
        ),
        ("projects", projects.len(), PROJECTS),
        ("worktrees", worktrees.len(), USED),
        ("models", models.unwrap_or_default(), MODELS),
    ];
    match lists.iter().find(|(_, len, most)| len > most) {
        Some((name, len, most)) => Err(format!(
            "sent {len} {name} in a usage history, over the {most} the app takes"
        )),
        None => Ok(()),
    }
}

/// Checks a remote's control `message` against the list caps, then clips its text.
pub(crate) fn check(message: &mut Value) -> Result<(), String> {
    let kind = message["type"].as_str().unwrap_or_default().to_owned();
    let lists = [
        ("projects", PROJECTS),
        ("sessions", SESSIONS),
        ("commits", COMMITS),
        ("comments", COMMENTS),
        ("terminals", TERMINALS),
    ];
    let people = message["people"].as_array().map_or(0, Vec::len);
    if kind == "presence" && people > PEOPLE {
        return Err(format!(
            "sent {people} people in presence, over the {PEOPLE} the app takes"
        ));
    }
    let silenced = message["spaces"].as_object().map_or(0, |of| of.len());
    if kind == "silences" && silenced > SILENCES {
        return Err(format!(
            "sent {silenced} silenced spaces, over the {SILENCES} the app takes"
        ));
    }
    for (list, most) in lists {
        let len = message[list].as_array().map_or(0, Vec::len);
        if kind == list && len > most {
            return Err(format!("sent {len} {list}, over the {most} the app takes"));
        }
    }
    let items = message["items"].as_array().map_or(0, Vec::len);
    if kind == "mentions" && items > MENTIONS {
        return Err(format!(
            "sent {items} mentions, over the {MENTIONS} the app takes"
        ));
    }
    if kind == "symbols" && items > SYMBOLS {
        return Err(format!(
            "sent {items} symbols, over the {SYMBOLS} the app takes"
        ));
    }
    if kind == "usage_history" {
        usage(message)?;
    }
    let timeline = timeline_items(&message["timeline"]);
    if kind == "timeline" && timeline > TIMELINE {
        return Err(format!(
            "sent a timeline of {timeline} items, over the {TIMELINE} the app takes"
        ));
    }
    // The resources (37.7): the terminals are few, their processes counted with those left.
    let open = message["terminals"].as_array();
    let open = open.map(Vec::as_slice).unwrap_or_default();
    let processes: usize = (open.iter().map(|terminal| &terminal["processes"]))
        .chain([&message["left"]])
        .map(|of| of.as_array().map_or(0, Vec::len))
        .sum();
    if kind == "resources" && (open.len() > TERMINALS || processes > PROCESSES) {
        return Err(format!(
            "sent {processes} processes of {} terminals, over the {PROCESSES} of {TERMINALS} the \
             app takes",
            open.len()
        ));
    }
    let threads = message["threads"].as_array().map(Vec::as_slice);
    let threads = threads.unwrap_or_default().iter();
    let threads: usize = threads
        .map(|thread| 1 + thread["comments"].as_array().map_or(0, Vec::len))
        .sum();
    if kind == "pull_threads" && threads > THREADS {
        return Err(format!(
            "sent {threads} review threads and comments, over the {THREADS} the app takes"
        ));
    }
    // References (30.3): every file's matches counted together.
    let files = message["files"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let found: usize = (files.iter())
        .map(|file| file["matches"].as_array().map_or(0, Vec::len))
        .sum();
    if kind == "references" && found > REFERENCES {
        return Err(format!(
            "sent {found} references, over the {REFERENCES} the app takes"
        ));
    }
    let locations = message["locations"].as_array().map_or(0, Vec::len);
    if kind == "definition" && locations > DEFINITIONS {
        return Err(format!(
            "sent {locations} definitions, over the {DEFINITIONS} the app takes"
        ));
    }
    if kind == "code_diagnostics" && items > DIAGNOSTICS {
        return Err(format!(
            "sent {items} diagnostics, over the {DIAGNOSTICS} the app takes"
        ));
    }
    let hunks = message["hunks"].as_array().map_or(0, Vec::len);
    if kind == "file_hunks" && hunks > HUNKS {
        return Err(format!(
            "sent {hunks} hunks, over the {HUNKS} the app takes"
        ));
    }
    let blocks = message["blocks"].as_array().map_or(&[][..], Vec::as_slice);
    let lines = blocks.iter().map(|b| b["lines"].as_u64().unwrap_or(0));
    let lines = lines.fold(0, u64::saturating_add);
    if kind == "moved" && lines > MOVED {
        return Err(format!(
            "sent {lines} moved lines, over the {MOVED} the app takes"
        ));
    }
    completions(message, &kind)?;
    prompt(message, &kind)?;
    walk(message, &kind, "")
}

/// A remote's `prompt_opened` and what it says of one later (38.11): its text at most [`PROMPT`]
/// bytes and its id [`ID`]. Neither is ever clipped: the text goes back into Claude's file.
fn prompt(message: &Value, kind: &str) -> Result<(), String> {
    let len = |field: &str| message[field].as_str().map_or(0, str::len);
    if !kind.starts_with("prompt_") {
        return Ok(());
    }
    if len("content") > PROMPT {
        return Err(format!(
            "sent a prompt of {} bytes, over the {PROMPT} the app takes",
            len("content")
        ));
    }
    if len("prompt") > ID {
        return Err(format!("sent a prompt's id over {ID} bytes"));
    }
    Ok(())
}

/// The turns, lanes and bars of a `timeline` (37.8).
fn timeline_items(timeline: &Value) -> usize {
    let len = |list: &Value| list.as_array().map_or(0, Vec::len);
    let lanes = timeline["shown"]["lanes"].as_array();
    let bars = lanes.map_or(0, |lanes| lanes.iter().map(|lane| len(&lane["bars"])).sum());
    len(&timeline["turns"]) + lanes.map_or(0, Vec::len) + bars
}

/// A remote's `completions` and `completion_doc` (31.5): at most [`COMPLETIONS`] items, each
/// (and the docs) with at most [`COMPLETION_EDITS`] further edits.
fn completions(message: &Value, kind: &str) -> Result<(), String> {
    let edits = |value: &Value| value["edits"].as_array().map_or(0, Vec::len);
    let list = message["items"].as_array().map_or(&[][..], Vec::as_slice);
    if kind == "completions" && list.len() > COMPLETIONS {
        return Err(format!(
            "sent {} completions, over the {COMPLETIONS} the app takes",
            list.len()
        ));
    }
    let most = match kind {
        "completions" => list.iter().map(edits).max().unwrap_or(0),
        "completion_doc" => edits(message),
        _ => 0,
    };
    if most > COMPLETION_EDITS {
        return Err(format!(
            "sent a completion with {most} edits, over the {COMPLETION_EDITS} the app takes"
        ));
    }
    Ok(())
}

/// Checks every list in `value` (a field `key` of a `kind` message) and clips its text.
fn walk(value: &mut Value, kind: &str, key: &str) -> Result<(), String> {
    match value {
        Value::Array(items)
            if kind == "conflicts"
                && matches!(key, "with" | "large" | "files" | "absent")
                && items.len() > CONFLICTS =>
        {
            Err(format!(
                "sent {} conflicts of a worktree, over the {CONFLICTS} the app takes",
                items.len()
            ))
        }
        Value::Array(items) if key == "unchecked" && items.len() > UNCHECKED => Err(format!(
            "sent {} reasons for not comparing a worktree, over the {UNCHECKED} the app takes",
            items.len()
        )),
        Value::Array(items) if items.len() > LIST => Err(format!(
            "sent a list of {} items, over the {LIST} the app takes",
            items.len()
        )),
        Value::Array(items) => items.iter_mut().try_for_each(|item| walk(item, kind, key)),
        Value::Object(fields) => fields
            .iter_mut()
            .try_for_each(|(key, value)| walk(value, kind, key)),
        Value::String(text) if (kind, key) == ("code_log", "text") => {
            // Its limit is in bytes (64 KiB), as the service keeps it.
            if text.len() > CODE_LOG {
                text.truncate(text.floor_char_boundary(CODE_LOG));
                text.push('…');
            }
            Ok(())
        }
        Value::String(text) if (kind, key) == ("hover_info", "markdown") => {
            text.truncate(text.floor_char_boundary(HOVER));
            Ok(())
        }
        // A completion (31.5): its labels and details clipped as its service clips them, its
        // docs at 32 KiB; a text it would insert is never cut.
        Value::String(text) if (kind, key) == ("completions", "label") => {
            clip(text, hive_protocol::COMPLETION_LABEL);
            Ok(())
        }
        Value::String(text) if (kind, key) == ("completions", "detail") => {
            clip(text, hive_protocol::COMPLETION_DETAIL);
            Ok(())
        }
        Value::String(text) if (kind, key) == ("completion_doc", "markdown") => {
            text.truncate(text.floor_char_boundary(COMPLETION_DOC));
            Ok(())
        }
        Value::String(text)
            if key == "text" && matches!(kind, "completions" | "completion_doc") =>
        {
            if text.len() > COMPLETION_TEXT {
                return Err(format!(
                    "sent a completion's text of {} bytes, over the {COMPLETION_TEXT} the app takes",
                    text.len()
                ));
            }
            Ok(())
        }
        Value::String(text) if CLIPPED.contains(&key) || CLIPPED_IN.contains(&(kind, key)) => {
            clip(text, TEXT);
            Ok(())
        }
        Value::String(text) if CLIPPED_LONG.contains(&(kind, key)) => {
            clip(text, LONG_TEXT);
            Ok(())
        }
        Value::String(text) if NAMES.contains(&(kind, key)) => {
            text.retain(|c| !c.is_control() && !bidi(c));
            clip(text, PERSON);
            Ok(())
        }
        Value::String(text) if PATHS.contains(&(kind, key)) => {
            clip(text, PATH);
            Ok(())
        }
        Value::Number(n) => {
            let size = SIZES
                .iter()
                .find(|(k, field, _)| (*k, *field) == (kind, key));
            if let Some((_, _, (least, most))) = size {
                let clamped = n.as_u64().unwrap_or(*least).clamp(*least, *most);
                *value = Value::from(clamped);
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Whether `c` overrides or marks the text's direction (U+202A–202E, U+2066–2069, U+200E,
/// U+200F, U+061C) or has no width (U+200B–200D, U+FEFF), which would let a name show as
/// another.
fn bidi(c: char) -> bool {
    matches!(
        c,
        '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{200B}'..='\u{200F}'
            | '\u{061C}'
            | '\u{FEFF}'
    )
}

/// Cuts `text` at `most` characters, marked with an ellipsis.
fn clip(text: &mut String, most: usize) {
    if let Some((end, _)) = text.char_indices().nth(most) {
        text.truncate(end);
        text.push('…');
    }
}

#[cfg(test)]
mod tests;

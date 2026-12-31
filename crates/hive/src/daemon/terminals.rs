//! Hive's terminals: their PTYs, opened, fed, copied to the app and closed (9.20).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use hive_protocol::multiplayer::SharedTerminal;
use hive_protocol::{AccountDir, Control, KeptTerminal, Quote, SpaceEnv};
use tokio::io::AsyncReadExt;

use super::{Session, State};
use crate::procs::Scan as _;
use crate::terminal::{self, Child, Input};
use crate::{osc, procs, projects, watch};

/// How a terminal that cannot open is refused: an `error`, or a resume's own answer (32.8q).
pub(super) type Refusal<'a> = dyn Fn(String) -> Control + Sync + 'a;

impl State {
    /// Whether `session` may watch the terminal `terminal` (29.14a): one open, not its own; a
    /// teammate's only in the shared scope, in a worktree it was sent. One rule for the list
    /// and the watch. Never a closed one held for its Undo (36.20).
    pub(super) fn lists(&self, session: &Session, terminal: &SharedTerminal) -> bool {
        let shared = || {
            let worktree = terminal.worktree.as_deref();
            self.in_scope().contains(&terminal.id)
                && worktree.is_some_and(|w| session.sees_worktree(w))
        };
        !session.channels().maps(terminal.id)
            && !self.holds.has(terminal.id)
            && (session.owner() || shared())
    }

    /// The terminals `session` may watch, in id order.
    pub(super) fn terminals_for(&self, session: &Session) -> Vec<SharedTerminal> {
        let listed: Vec<SharedTerminal> = self.listed().values().cloned().collect();
        listed
            .into_iter()
            .filter(|t| self.lists(session, t))
            .collect()
    }

    /// Tells `session` the terminals it may watch, when that is news to it (29.14a; at first it
    /// has none).
    pub(super) fn terminals_to(&self, session: &Session) {
        let terminals = self.terminals_for(session);
        if session.tell_terminals(&terminals) {
            self.reply(session, 0, &Control::Terminals { terminals });
        }
    }

    /// Tells every session the terminals it may watch, when that changed (29.14a): none once
    /// sharing turns off, so no list goes stale.
    pub(super) async fn terminals_changed(&self) {
        let shared = self.shared_now();
        self.rescope(shared);
        for session in self.apps.all() {
            let terminals = match shared {
                true => self.terminals_for(&session),
                false => Vec::new(),
            };
            if session.tell_terminals(&terminals) {
                self.reply(&session, 0, &Control::Terminals { terminals });
            }
        }
    }

    /// Which terminals are in the shared scope now (29.14a): each in a worktree of a project
    /// of a shared space, while `shared`. One newly in is floored (no teammate reads what it
    /// printed before, the orchestrator's default); one that left is unwatched by every
    /// teammate watching it, told it ended there.
    pub(super) fn rescope(&self, shared: bool) {
        let listed: Vec<SharedTerminal> = self.listed().values().cloned().collect();
        let now: HashSet<u32> = match shared {
            true => {
                let scope = self.shared_scope();
                let projects = tokio::task::block_in_place(|| self.projects.list());
                let held = |worktree: &str| {
                    let holding = |p: &&hive_protocol::Project| {
                        p.worktrees.iter().any(|w| w.path == worktree)
                    };
                    projects
                        .iter()
                        .find(holding)
                        .is_some_and(|p| scope.holds(p))
                };
                let inside = listed
                    .iter()
                    .filter(|t| t.worktree.as_deref().is_some_and(held));
                inside.map(|t| t.id).collect()
            }
            false => HashSet::new(),
        };
        // Floored before it is in the scope, so no watch of it reads below the floor.
        let was = self.in_scope().clone();
        for id in now.difference(&was) {
            if let Some((_, output)) = self.inputs().get(id) {
                output.floor();
            }
        }
        *self.in_scope() = now.clone();
        for id in was.difference(&now) {
            for session in self.apps.all().iter().filter(|s| !s.owner()) {
                self.watch_over(session, *id);
            }
            // A teammate driving it, connected or dropped, no longer may: back to its opener.
            self.give_back_guest(*id);
        }
    }

    /// Gives every terminal open a ring (29.14a): the service is shared now, so they can be
    /// watched.
    #[cfg(unix)]
    pub(super) fn ring_all(&self) {
        for (_, output) in self.inputs().values() {
            output.ring();
        }
    }

    /// From now on no watcher of any terminal reads what it wrote before (29.14a, the
    /// orchestrator's default): someone newly listed never reads what was printed before.
    #[cfg(unix)]
    pub(super) fn floor_all(&self) {
        for (_, output) in self.inputs().values() {
            output.floor();
        }
    }

    /// `session` watches the terminal `terminal` on its `channel` from offset `from` (29.14a):
    /// `terminal_opened` there, then its output as its own window lets it. Refused with `error`
    /// for a channel it uses, a terminal that is not open or is its own, or one with no ring
    /// (a service not shared).
    pub(super) fn watch_terminal(
        &self,
        session: &Session,
        channel: u32,
        (terminal, from): (u32, u64),
    ) {
        let refused = |message: String| self.reply(session, channel, &Control::Error { message });
        if channel == 0 {
            return refused("terminal channels start at 1".to_owned());
        }
        if session.channels().terminal(channel, false).is_some()
            || session.spectating.holds(channel)
        {
            return refused(format!("terminal {channel} is already open"));
        }
        if session.channels().maps(terminal) || session.spectating.channel_of(terminal).is_some() {
            return refused(format!("terminal {terminal} is yours already"));
        }
        let listed = self.listed().get(&terminal).cloned();
        let output = self
            .inputs()
            .get(&terminal)
            .map(|(_, output)| output.clone());
        let (Some(listed), Some(output)) = (listed, output) else {
            return refused(format!("terminal {terminal} is not open"));
        };
        // The same rule as its list: never one it may not see.
        if !self.lists(session, &listed) {
            return refused(format!("terminal {terminal} is not open"));
        }
        if !output.has_ring() {
            return refused(format!("terminal {terminal} is not shared"));
        }
        let queued = session
            .spectating
            .start(channel, (terminal, Some(output.clone())));
        let watcher = terminal::Watcher {
            key: session.id,
            frames: session.terminal.clone(),
            channel,
            queued,
        };
        let opened = Control::TerminalOpened {
            worktree: listed.worktree.clone(),
            account: listed.account.clone(),
        };
        self.reply(session, channel, &opened);
        // Who drives it, before its output (29.14b).
        self.tell_driving_to(session, terminal);
        // It has a ring (above), and rings are never taken away.
        let _ = output.watch(watcher, from);
    }

    /// `session` stops watching the terminal its `channel` names (29.14a); nothing for one it
    /// does not watch.
    pub(super) fn unwatch_terminal(&self, session: &Session, channel: u32) {
        let Some(terminal) = session.spectating.stop(channel) else {
            return;
        };
        if let Some((_, output)) = self.inputs().get(&terminal) {
            output.unwatch(session.id);
        }
    }

    /// `session`'s watch of `terminal`, if it has one, ends, told that the terminal did.
    pub(super) fn watch_over(&self, session: &Session, terminal: u32) {
        if let Some(channel) = session.spectating.channel_of(terminal) {
            self.unwatch_terminal(session, channel);
            self.reply(session, channel, &Control::TerminalExited { code: None });
        }
    }

    /// `session` stops watching every terminal it watches (its app is gone).
    pub(super) fn unwatch_all(&self, session: &Session) {
        for channel in session.spectating.channels() {
            self.unwatch_terminal(session, channel);
        }
    }

    /// The driver's resize of `session`'s terminal `channel` (a watcher's is never sent): the
    /// PTY's, and `terminals` again (29.14a).
    pub(super) async fn resize(&self, session: &Session, channel: u32, (cols, rows): (u16, u16)) {
        // Within what a watcher's page shows (29.14a's limits): a teammate driving it never sets
        // the owner's PTY to nothing or to a huge size.
        let (cols, rows) = (cols.clamp(2, 1000), rows.clamp(1, 500));
        let Some(terminal) = self.terminal_typed(session, channel) else {
            return;
        };
        if !self.drives(session, terminal) {
            return;
        }
        self.input(session, channel, Input::Resize { cols, rows });
        let changed = match self.listed().get_mut(&terminal) {
            Some(listed) => {
                let size = (listed.cols, listed.rows);
                (listed.cols, listed.rows) = (cols, rows);
                size != (cols, rows)
            }
            None => false,
        };
        if changed {
            // The apps not driving it show it at the driver's size (29.14b).
            for other in self.apps.all().iter().filter(|s| s.id != session.id) {
                self.tell_driving_to(other, terminal);
            }
            self.terminals_changed().await;
        }
    }

    /// Queues input or a resize of `session`'s terminal `channel`; ignored once the terminal is
    /// gone, or when the session does not know it. Input its program has not read up to
    /// [`terminal::INPUT_CAP`] refuses more: the session is told on that channel (Q17), its app
    /// shows it.
    pub(super) fn input(&self, session: &Session, channel: u32, input: Input) {
        // Only its driver's reaches it (29.14b): anyone else's is dropped.
        let Some(terminal) = self.terminal_typed(session, channel) else {
            return;
        };
        if !self.drives(session, terminal) {
            return;
        }
        let refused = match self.inputs().get(&terminal) {
            Some((typing, _)) => typing.send(input).err(),
            None => None,
        };
        if let Some(message) = refused {
            let message = message.to_owned();
            self.reply(session, channel, &Control::Error { message });
        }
    }

    /// `session`'s app wrote `bytes` of its terminal `channel`'s output to its screen (9.19);
    /// ignored once the terminal is gone. A watcher's makes room in its own window only
    /// (29.14a): only the driver's paces the PTY.
    pub(super) fn ack(&self, session: &Session, channel: u32, bytes: u32) {
        let Some(terminal) = self.terminal_typed(session, channel) else {
            return;
        };
        let output = self.inputs().get(&terminal).map(|(_, o)| o.clone());
        let Some(output) = output else {
            return;
        };
        match self.drives(session, terminal) {
            true => output.ack(bytes),
            false => output.watched(session.id, bytes),
        }
    }

    /// Whether another session than `but` has the terminal `terminal` (it opened or attached
    /// it).
    fn taken(&self, terminal: u32, but: Option<&Session>) -> bool {
        let others = self.apps.all();
        let others = others
            .iter()
            .filter(|s| but.is_none_or(|but| s.id != but.id));
        others.into_iter().any(|s| s.channels().maps(terminal))
    }

    /// The terminals a dropped or replaced app connection left running (26.15), for a new one
    /// (`terminals_kept`, 26.16), by the service's id; never one another session has. `None`
    /// when there is none.
    pub(super) fn terminals_kept(&self) -> Option<Control> {
        let places: Vec<KeptTerminal> = self.kept().values().cloned().collect();
        let places: Vec<KeptTerminal> = (places.into_iter())
            .filter(|place| !self.taken(place.channel, None) && !self.holds.has(place.channel))
            .collect();
        let inputs = self.inputs();
        let mut terminals: Vec<KeptTerminal> = (places.into_iter())
            .filter_map(|place| {
                let (_, output) = inputs.get(&place.channel)?;
                let offset = output.kept(crate::ring::Ring::end)?;
                Some(KeptTerminal { offset, ..place })
            })
            .collect();
        terminals.sort_by_key(|t| t.channel);
        (!terminals.is_empty()).then_some(Control::TerminalsKept { terminals })
    }

    /// `session`'s `attach_terminal` (26.16) on its `channel`: the terminal that channel names
    /// sends its output to the session's queue, on that channel, after what it wrote from offset
    /// `from` on ([`terminal::Output::reattach`]). One that ended meanwhile answers
    /// `terminal_exited` (its exit went to no app); one that is not kept, or that another
    /// session has, an error. One held since its tab closed is taken back (36.20).
    pub(super) async fn attach(&self, session: &Session, channel: u32, from: u64) {
        if self.undo_close(session, channel).await {
            return;
        }
        // A watched terminal is its driver's to attach (29.14a): never a watcher's, nor on a
        // channel whose watch's output its queue still holds.
        if session.spectating.holds(channel) {
            let message = format!("terminal {channel} is not kept");
            return self.reply(session, channel, &Control::Error { message });
        }
        let terminal = session.terminal_of(channel);
        let output = terminal.and_then(|t| self.inputs().get(&t).map(|(_, output)| output.clone()));
        let reply = match (terminal, output) {
            (Some(terminal), Some(output)) if !self.taken(terminal, Some(session)) => {
                // Its app forgot whether Hive follows its `claude` (39.14): the next tick says.
                if let Some(open) = self.terminals.lock().await.get_mut(&terminal) {
                    open.watch.reattached();
                }
                // Another app drives it now (29.14b): this one watches it, as its opener's.
                if self.attach_watching(session, (channel, terminal), &output, from) {
                    return;
                }
                // Its writer counts the replay down from the first byte: registered before any
                // is queued.
                let register = |queue| session.spectating.drive(channel, (terminal, queue));
                if output.reattach(session.terminal.clone(), (channel, from), &register) {
                    session.channels().map(channel, terminal);
                    self.reattached(terminal, session);
                    #[cfg(unix)]
                    self.prompts_to(session);
                    return;
                }
                Control::Error {
                    message: format!("terminal {channel} is not kept"),
                }
            }
            (_, None) => Control::TerminalExited { code: None },
            (_, Some(_)) => Control::Error {
                message: format!("terminal {channel} is not kept"),
            },
        };
        self.reply(session, channel, &reply);
    }

    /// The service's id for a terminal `session` opens on its `channel`: the channel itself,
    /// as with one app, unless another session has a terminal by that id; then the next id no
    /// terminal and no session has. Called with the terminals held.
    pub(super) fn new_terminal(
        &self,
        session: &Session,
        channel: u32,
        open: &HashSet<u32>,
    ) -> Result<u32, String> {
        if channel == 0 {
            return Err("terminal channels start at 1".to_owned());
        }
        // A channel a watch has, or had with output still queued (29.14a).
        if session.spectating.holds(channel) {
            return Err(format!("terminal {channel} is already open"));
        }
        let mine = session.channels().terminal(channel, false);
        let others = self.taken(channel, Some(session));
        if mine.is_some_and(|t| open.contains(&t)) || (open.contains(&channel) && !others) {
            return Err(format!("terminal {channel} is already open"));
        }
        let mut issued = self.issued();
        // Never one given before while the service runs (29.14a).
        let id =
            if !open.contains(&channel) && !self.taken(channel, None) && !issued.contains(&channel)
            {
                channel
            } else {
                let sessions = self.apps.all();
                let mapped = sessions
                    .iter()
                    .flat_map(|s| s.channels().mapped().collect::<Vec<_>>());
                let given = issued.iter().copied();
                let highest = open
                    .iter()
                    .copied()
                    .chain(mapped)
                    .chain(given)
                    .fold(channel, u32::max);
                highest
                    .checked_add(1)
                    .ok_or_else(|| "no terminal id is left".to_owned())?
            };
        issued.insert(id);
        Ok(id)
    }

    /// Opens a terminal of `(cols, rows)` in `cwd` on `session`'s `channel`, as the `account`
    /// asked for (12.2; its project's space's when `None`, 22.5), its output going to the
    /// session's queue; with a ring when the session gave `keep_secs` (26.15). Decided by that
    /// session, never by the one attached when the spawn comes, which a takeover may change
    /// meanwhile. Refused with `error`.
    pub(super) async fn open(
        self: &Arc<Self>,
        session: &Session,
        channel: u32,
        cwd: &str,
        size: (u16, u16),
        account: Option<AccountDir>,
    ) {
        let error = |message| Control::Error { message };
        self.open_as(session, channel, (cwd, size), account, (&error, None))
            .await;
    }

    /// [`State::open`], refused with what `failed` makes of why, and with `typed` (32.8q: the
    /// line resuming a session) queued as its first input, before anything its app types.
    pub(super) async fn open_as(
        self: &Arc<Self>,
        session: &Session,
        channel: u32,
        (cwd, (cols, rows)): (&str, (u16, u16)),
        account: Option<AccountDir>,
        (failed, typed): (&Refusal<'_>, Option<bytes::Bytes>),
    ) {
        let (frames, kept) = (session.terminal.clone(), session.keep.is_some());
        // Never in a network or device folder: placing it would open it.
        #[cfg(windows)]
        if let Err(err) = crate::windows::local(std::path::Path::new(cwd)) {
            return self.reply(session, channel, &failed(err.to_string()));
        }
        // Its space's environment (6.14) with its Claude account (the asked one, 12.2, else the
        // space's, 22.5) and its GitHub account's token (9.30), and its worktree's `HIVE_*`
        // (6.8), placed before the lock since placing lists worktrees.
        let mut space = tokio::task::block_in_place(|| self.projects.space_env(cwd));
        space.claude_account = match self.settings.claude_dir(account, space.claude_account) {
            Ok(dir) => dir,
            Err(message) => return self.reply(session, channel, &failed(message)),
        };
        let claude_dir = space.claude_account.clone();
        let mut env = self.terminal_vars(session, &space);
        if space.gh_account.is_some() {
            let gh = self.gh().await;
            match tokio::task::block_in_place(|| gh.vars(&space)) {
                Ok(vars) => env.extend(vars),
                // It still opens, and the human sees it would not act as the space's account.
                Err(message) => {
                    eprintln!("hive: warning: {message}");
                    self.reply(session, 0, &Control::Notice { message });
                }
            }
        }
        let account = self.settings.account_name(claude_dir.as_deref());
        let place = tokio::task::block_in_place(|| projects::place(&self.projects.list(), cwd));
        let worktree = place.as_ref().map(|(_, worktree)| worktree.clone());
        env.extend(tokio::task::block_in_place(|| self.hive_env(place)));
        let shell = self.settings.get().0.terminal.shell;
        // The locale's variables (D18.2), read at start; still being read, waited for here,
        // never under the lock below.
        #[cfg(unix)]
        tokio::task::block_in_place(terminal::locale_env);
        let opened = {
            let mut terminals = self.terminals.lock().await;
            let ids: HashSet<u32> = terminals.keys().copied().collect();
            // An id no open terminal has.
            match self.new_terminal(session, channel, &ids) {
                Err(message) => Err(message),
                Ok(id) => {
                    let size = (cols, rows);
                    // What it leaves behind once closed is known by it (37.7).
                    let key = self.terminal_keys.of(id);
                    env.extend(key.map(|key| (hive_protocol::TERMINAL_KEY, key)));
                    terminal::spawn(id, cwd, size, &self.bin_dir, &env, shell).map(
                        |(mut terminal, input, pty, child)| {
                            terminal.claude_dir = claude_dir;
                            let last = terminal.last_output.clone();
                            let session_id = terminal.session;
                            terminals.insert(id, terminal);
                            session.channels().map(channel, id);
                            let output = terminal::Output::new(channel, frames, kept);
                            session.spectating.drive(channel, (id, output.queue()));
                            // Far below the queue's cap: never refused.
                            if let Some(typed) = typed {
                                let _ = input.send(Input::Data(typed));
                            }
                            self.inputs().insert(id, (input, output.clone()));
                            // A shared service's has a ring, to be watched (29.14a): asked once
                            // it is in `inputs`, so sharing turning on meanwhile (`ring_all`)
                            // misses none.
                            output.ring_if(self.shared_now());
                            let entry = SharedTerminal {
                                id,
                                opener: self.login_of(session),
                                opener_name: self.name_of(session),
                                driver: self.login_of(session),
                                driver_name: self.name_of(session),
                                cwd: cwd.to_owned(),
                                worktree: worktree.clone(),
                                cols,
                                rows,
                                account: account.clone(),
                            };
                            self.listed().insert(id, entry);
                            // Its opener drives it (29.14b).
                            self.opened_by(id, session);
                            if kept {
                                let place = KeptTerminal {
                                    channel: id,
                                    cwd: cwd.to_owned(),
                                    worktree: worktree.clone(),
                                    account: account.clone(),
                                    offset: 0,
                                };
                                self.kept().insert(id, place);
                            }
                            // Before the pump starts: a shell that exits at once removes it.
                            if let Some(worktree) = worktree.clone() {
                                let mut worktrees = self
                                    .terminal_worktrees
                                    .lock()
                                    .unwrap_or_else(PoisonError::into_inner);
                                worktrees.insert(id, worktree);
                            }
                            let state = self.clone();
                            let pumped = (state, id, session_id);
                            tokio::spawn(pump(pumped, pty, child, output, last));
                        },
                    )
                }
            }
        };
        if opened.is_ok() {
            self.tick.notify_one();
            self.terminals_changed().await;
        }
        let ok = opened.is_ok();
        let reply = match opened {
            Ok(()) => Control::TerminalOpened { worktree, account },
            Err(message) => failed(message),
        };
        self.reply(session, channel, &reply);
        self.tell_opened(session, channel, ok);
        // A subagent's worktree the human opened a terminal in shows again.
        let agents = self.agents.lock().await;
        self.owned_changed(&agents).await;
    }

    /// A terminal `session` opened on `channel` (when `ok`), of a shared service: its id and
    /// driver, so its tab names who is on it (29.14b).
    fn tell_opened(&self, session: &Session, channel: u32, ok: bool) {
        let id = session
            .terminal_of(channel)
            .filter(|_| ok && self.shared_now());
        if let Some(id) = id {
            self.tell_driving_to(session, id);
        }
    }

    /// A terminal's variables from its space (6.14): its Claude account (`CLAUDE_CONFIG_DIR`,
    /// a terminal's only: never git's or `gh`'s), its git identity and GitHub folder; for a
    /// teammate's, their git author (D29.2), after the space's so it wins.
    fn terminal_vars(&self, session: &Session, space: &SpaceEnv) -> Vec<(&'static str, String)> {
        let claude = (space.claude_account.iter()).map(|dir| ("CLAUDE_CONFIG_DIR", dir.clone()));
        let mut env: Vec<_> = claude.chain(crate::spaces::vars(space)).collect();
        env.extend(self.git_author(session));
        env
    }

    /// The terminal `session`'s `channel` names, as [`Session::terminal_of`]; never another
    /// session's, nor a teammate's whose session ended (29.13b). A channel it watches a
    /// terminal on is its callers' to tell apart first (`close`, `terminal_typed`).
    pub(super) fn terminal_for(&self, session: &Session, channel: u32) -> Option<u32> {
        let terminal = session.terminal_of(channel)?;
        let mine = session.channels().maps(terminal);
        let theirs = self.foreign().contains(&terminal) || self.taken(terminal, Some(session));
        (mine || !theirs).then_some(terminal)
    }

    /// Answers `quote_for_agent` `id` (38.10) for the terminal on `channel`: `quote`'s text, or no
    /// text when no `claude` runs there. The agent of one that crashed stays while its terminal
    /// lives, and so does what it asked the terminal for (bracketed pastes); a shell that takes
    /// none (macOS's bash 3.2) would run each line of the text as it comes.
    pub(super) async fn quote_for_agent(
        &self,
        session: &Session,
        channel: u32,
        id: u64,
        quote: Quote,
    ) {
        // First: git may take a while, and what runs there is to be known at the end.
        let text = self.quoted(quote);
        let terminal = self.terminal_for(session, channel);
        let shell = {
            let terminals = self.terminals.lock().await;
            terminal
                .and_then(|id| terminals.get(&id))
                .map(|t| t.session)
        };
        let runs = shell.is_some_and(|shell| {
            let list = || procs::SystemScan::default().in_sessions(&HashSet::from([shell]));
            !watch::claude_sessions(&tokio::task::block_in_place(list)).is_empty()
        });
        let (paste, error) = match runs {
            true => (text, None),
            false => (String::new(), Some(NO_CLAUDE.to_owned())),
        };
        self.reply(session, 0, &Control::Quoted { id, paste, error });
    }

    /// `quote`'s text, with what a page says of an element checked (38.14). Blocks on git.
    pub(super) fn quoted(&self, quote: Quote) -> String {
        tokio::task::block_in_place(|| {
            let quote = crate::element::checked(&self.projects, &self.ports, quote);
            crate::quote::for_agent(&quote)
        })
    }

    /// Ends the processes of the terminals `ids` (the service's), each exit reported by
    /// [`pump`].
    pub(super) async fn end_terminals(&self, ids: &[u32]) {
        let terminals = self.terminals.lock().await;
        let sessions: Vec<i32> = ids
            .iter()
            .filter_map(|id| terminals.get(id))
            .map(|t| t.session)
            .collect();
        drop(terminals);
        terminal::end_sessions(&sessions).await;
    }

    /// Ends the processes of `session`'s terminal `channel`, off the frame loop; its exit is
    /// reported by [`pump`]. On a channel it watches, it only stops watching.
    pub(super) fn close(self: &Arc<Self>, session: &Session, channel: u32) {
        // On a watch's channel it stops watching (29.14a): a watched terminal is its driver's
        // to end.
        if session.spectating.watches(channel) {
            self.unwatch_terminal(session, channel);
            return;
        }
        let Some(id) = self.terminal_for(session, channel) else {
            return;
        };
        let state = self.clone();
        // One held for its Undo (36.20): its time is over.
        let held = self.holds.over(&[id]);
        tokio::spawn(async move {
            state.end_held(held).await;
            let terminal = state.terminals.lock().await.get(&id).map(|t| t.session);
            if let Some(session) = terminal {
                terminal::end_sessions(&[session]).await;
            }
        });
    }
}

impl State {
    /// Whether the terminals' tick has anything to do (19.3): a terminal is open (its agents'
    /// silence rule, its unhooked `claude`), the app has a usage window (its reset, its pace),
    /// or a silenced space has a time to end at (36.15). None starts without waking the tick.
    pub(super) async fn ticking(&self) -> bool {
        // One lock at a time.
        let open = !self.terminals.lock().await.is_empty();
        open || self.silences.timed() || self.usage.lock().await.shown()
    }
}

/// Warns the app about terminals running a `claude` that sends no hook events (and tells it when
/// that is over), and applies the silence rule to agents whose terminal went quiet; sends the
/// session usage when it changed (12.1: its reset, a space switch). Every `every` while
/// [`State::ticking`], asleep otherwise.
/// Processes are read only when some terminal printed since the last tick (a `claude` that
/// starts or exits prints) or a watch is still pending.
pub(super) async fn watch_terminals(
    state: Arc<State>,
    mut scan: impl procs::Scan,
    every: Duration,
) {
    let mut ticks = tokio::time::interval(every);
    // Each terminal's last output as of the last tick.
    let mut printed = HashMap::new();
    loop {
        ticks.tick().await;
        if !state.ticking().await {
            state.tick.notified().await;
            // The next tick a whole interval from now, not a burst of the ones missed asleep.
            ticks.reset();
            continue;
        }
        let (sessions, last_output, pending) = {
            let terminals = state.terminals.lock().await;
            let sessions: HashSet<i32> = terminals.values().map(|t| t.session).collect();
            let last_output: HashMap<u32, Instant> = (terminals.iter())
                .map(|(channel, t)| (*channel, t.last_output.get()))
                .collect();
            let pending = terminals.values().any(|t| t.watch.pending());
            (sessions, last_output, pending)
        };
        let due = pending || last_output != printed;
        printed.clone_from(&last_output);
        let now = Instant::now();
        if due && !sessions.is_empty() {
            // Only the terminals' processes, read on a blocking thread.
            let list = || watch::claude_sessions(&scan.in_sessions(&sessions));
            let running = tokio::task::block_in_place(list);
            // Not of one held for its Undo (36.20): told once it is taken back.
            let changes: Vec<(u32, watch::Change)> = (state.terminals.lock().await.iter_mut())
                .filter(|(channel, _)| !state.holds.has(**channel))
                .filter_map(|(channel, t)| {
                    let session = t.session;
                    let change = t.watch.tick(running.contains(&session), now)?;
                    Some((*channel, change))
                })
                .collect();
            for (channel, change) in changes {
                let message = match change {
                    watch::Change::Unhooked => Control::UnhookedAgent,
                    watch::Change::Over => Control::UnhookedAgentOver,
                };
                state.to_app(channel, &message).await;
            }
        }
        // Not under the terminals lock: placing a new agent holds the agents lock while git runs.
        state.tick_agents(&last_output, now).await;
        state.end_silences(crate::hook::now_ms()).await;
        state.send_usage().await;
    }
}

/// Why a quoted text is not to be pasted into a terminal (38.10).
const NO_CLAUDE: &str = "Claude Code is not running in its terminal";

/// Time the output still gets once the shell exited while another process keeps the PTY
/// open (9.15).
const DRAIN: Duration = Duration::from_millis(200);

/// Copies PTY output to the app until the shell exits, then reports the exit. The copy takes
/// no lock (9.13); only the exit does. A disowned job or a `setsid` child can keep the PTY
/// open after the shell exits (risk 9): the output gets [`DRAIN`], then the terminal's other
/// process groups end as when its tab closes (#18).
async fn pump(
    (state, channel, session): (Arc<State>, u32, i32),
    mut pty: terminal::Pty,
    mut child: Child,
    output: terminal::Output,
    last_output: terminal::LastOutput,
) {
    let copy = copy(&state, channel, &mut pty, &output, &last_output);
    tokio::pin!(copy);
    let status = tokio::select! {
        () = &mut copy => child.wait().await,
        status = child.wait() => {
            let _ = tokio::time::timeout(DRAIN, &mut copy).await;
            status
        }
    };
    // Whether or not they still hold the PTY (macOS revokes it when the shell exits).
    terminal::end_sessions(&[session]).await;
    let code = status.ok().and_then(|status| status.code());
    {
        let mut terminals = state.terminals.lock().await;
        terminals.remove(&channel);
        state.inputs().remove(&channel);
        state.kept().remove(&channel);
        state
            .terminal_worktrees
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&channel);
        let mut agents = state.agents.lock().await;
        state.send_timelines(&agents, crate::hook::now_ms());
        for (id, _) in agents.extract_if(|_, a| a.channel == channel) {
            state.forget_marks(&id);
            state.to_app(channel, &Control::AgentRemoved { id }).await;
        }
        state.owned_changed(&agents).await;
        // Its agent's session no longer runs.
        state.sessions_poke.notify_one();
    }
    // One held for its Undo (36.20) says so once it is taken back, or over.
    if !state.holds.exited(channel, code) {
        state.exit(channel, code).await;
    }
}

impl State {
    /// The terminal `id` ended with `code`: its app is told, and it is forgotten.
    pub(super) async fn exit(&self, id: u32, code: Option<i32>) {
        self.to_app(id, &Control::TerminalExited { code }).await;
        self.forget_terminal(id);
        self.terminals_changed().await;
    }

    /// The terminal `id` ended: no session knows it any more, nor watches it, and it is no
    /// longer listed; its id is never given again (29.14a).
    fn forget_terminal(&self, id: u32) {
        for session in self.apps.all() {
            let watched = session.spectating.channel_of(id);
            watched.map(|channel| session.spectating.stop(channel));
            session.channels().unmap(id);
            session.spectating.forget(id);
        }
        self.foreign().remove(&id);
        self.listed().remove(&id);
        self.drives.forget(id);
    }
}

/// Copies PTY output to the app until the PTY closes or the app is gone. While the app is
/// behind, the PTY is not read, so the program in it waits (9.19). The OSC sequences the
/// service acts on (17.25, [`osc`]) are read on the way, each after the output holding it.
async fn copy(
    state: &Arc<State>,
    channel: u32,
    pty: &mut terminal::Pty,
    output: &terminal::Output,
    last_output: &terminal::LastOutput,
) {
    let mut buf = vec![0; 64 * 1024];
    let (mut scanner, mut shell) = (osc::Scanner::default(), osc::Shell::default());
    while let Ok(n @ 1..) = pty.read(&mut buf).await {
        last_output.touch();
        let signals = scanner.feed(&buf[..n]);
        if !output.send(&buf[..n]).await {
            break;
        }
        let (progress, alerts) = shell.read(signals, Instant::now());
        if let Some(progress) = progress {
            output.control(&progress);
        }
        for alert in alerts {
            state.alert(channel, alert);
        }
    }
}

impl State {
    /// Sends what `alert` of terminal `channel` amounts to ([`osc::alerts`], [`osc::message`]), off the
    /// output's path: whether an agent runs there takes the agents lock (9.13).
    fn alert(self: &Arc<Self>, channel: u32, alert: osc::Alert) {
        let state = self.clone();
        tokio::spawn(async move {
            let agent = state
                .agents
                .lock()
                .await
                .values()
                .any(|a| a.channel == channel);
            let secs = state.settings.get().0.notifications.command_secs;
            let watched = state.watches(channel);
            if osc::alerts(&alert, secs, agent, watched) {
                state.terminal_alert(channel, &alert, watched);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hive_protocol::Frame;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::sync::mpsc;

    const EVERY: Duration = Duration::from_millis(10);

    /// A process source that counts its listings; session 7 runs a `claude` when `claude`.
    #[derive(Clone, Default)]
    struct Counting {
        listings: Arc<AtomicUsize>,
        claude: bool,
    }

    impl procs::Scan for Counting {
        fn in_sessions(&mut self, sessions: &HashSet<i32>) -> Vec<procs::Proc> {
            self.listings.fetch_add(1, Ordering::SeqCst);
            let claude = procs::Proc {
                pid: 8,
                pgrp: 8,
                session: 7,
                comm: "claude".into(),
            };
            (self.claude && sessions.contains(&7))
                .then_some(claude)
                .into_iter()
                .collect()
        }
    }

    impl Counting {
        fn listings(&self) -> usize {
            self.listings.load(Ordering::SeqCst)
        }

        /// Waits, a hundred ticks at most, until there were `n` listings.
        async fn until(&self, n: usize) {
            for _ in 0..100 {
                if self.listings() >= n {
                    return;
                }
                tokio::time::sleep(EVERY).await;
            }
        }
    }

    /// Opens a terminal of session 7 as `open` does, without a shell; its output.
    async fn open(state: &State) -> terminal::LastOutput {
        let last_output = terminal::LastOutput::new();
        let terminal = terminal::Terminal {
            session: 7,
            watch: watch::Watch::default(),
            last_output: last_output.clone(),
            claude_dir: None,
        };
        state.terminals.lock().await.insert(1, terminal);
        state.tick.notify_one();
        last_output
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn processes_are_listed_only_after_output_or_while_a_claude_is_unanswered() {
        let dir = tempfile::tempdir().unwrap();
        let state = super::super::test_state(dir.path());
        let scan = Counting::default();
        let task = tokio::spawn(watch_terminals(state.clone(), scan.clone(), EVERY));
        // No terminal: no listing.
        tokio::time::sleep(EVERY * 10).await;
        assert_eq!(scan.listings(), 0);
        // A new terminal is listed once, then not while it stays quiet.
        let output = open(&state).await;
        scan.until(1).await;
        tokio::time::sleep(EVERY * 10).await;
        assert_eq!(scan.listings(), 1);
        // Output: listed once more.
        output.touch();
        scan.until(2).await;
        tokio::time::sleep(EVERY * 10).await;
        assert_eq!(scan.listings(), 2);
        task.abort();

        // A `claude` that sent no `SessionStart` yet is listed every tick, though quiet.
        let state = super::super::test_state(dir.path());
        let scan = Counting {
            claude: true,
            ..Counting::default()
        };
        let task = tokio::spawn(watch_terminals(state.clone(), scan.clone(), EVERY));
        open(&state).await;
        scan.until(5).await;
        assert!(scan.listings() >= 5);
        // Hooked: quiet again (a tick already under way may still list).
        state
            .terminals
            .lock()
            .await
            .get_mut(&1)
            .unwrap()
            .watch
            .hooked();
        let hooked = scan.listings();
        tokio::time::sleep(EVERY * 10).await;
        assert!(scan.listings() <= hooked + 1);
        task.abort();
    }

    /// The warning of a `claude` without hooks waits while its closed terminal is held (36.20).
    #[tokio::test(flavor = "multi_thread")]
    async fn an_unhooked_claude_in_a_held_terminal_is_told_once_it_is_taken_back() {
        let dir = tempfile::tempdir().unwrap();
        let state = super::super::test_state(dir.path());
        let (_app, mut told, _) = super::super::test_app(&state, None);
        let output = open(&state).await;
        // A `claude` seen for a while without an event.
        let long_ago = Instant::now()
            .checked_sub(watch::UNHOOKED_AFTER + Duration::from_secs(1))
            .unwrap();
        let ticked = state
            .terminals
            .lock()
            .await
            .get_mut(&1)
            .unwrap()
            .watch
            .tick(true, long_ago);
        assert_eq!(ticked, None);
        state.holds.keep(1);
        let scan = Counting {
            claude: true,
            ..Counting::default()
        };
        let task = tokio::spawn(watch_terminals(state.clone(), scan.clone(), EVERY));
        scan.until(5).await;
        assert!(told.try_recv().is_err());
        state.holds.give(1);
        output.touch();
        let warned = tokio::time::timeout(Duration::from_secs(5), told.recv()).await;
        let frame = warned.unwrap().unwrap();
        assert_eq!(
            (frame.channel, frame.to_control().unwrap()),
            (1, Control::UnhookedAgent)
        );
        // It ends, or its hooks come after all: taken back (39.14).
        (state.terminals.lock().await.get_mut(&1).unwrap().watch).hooked();
        let over = tokio::time::timeout(Duration::from_secs(5), told.recv()).await;
        let frame = over.unwrap().unwrap();
        assert_eq!(
            (frame.channel, frame.to_control().unwrap()),
            (1, Control::UnhookedAgentOver)
        );
        task.abort();
    }

    /// An app attached again is told again of a `claude` Hive cannot follow (39.14).
    #[tokio::test(flavor = "multi_thread")]
    async fn an_unhooked_claude_is_told_again_to_an_app_attached_again() {
        let dir = tempfile::tempdir().unwrap();
        let state = super::super::test_state(dir.path());
        let (app, _told, _) = super::super::test_app(&state, None);
        open(&state).await;
        let (frames, _queued) = mpsc::unbounded_channel();
        output(&state, 1, &frames, true).detach(&frames);
        let start = Instant::now();
        let tick = async |after: Duration| {
            let mut terminals = state.terminals.lock().await;
            let watch = &mut terminals.get_mut(&1).unwrap().watch;
            watch.tick(true, start + after)
        };
        assert_eq!(tick(Duration::ZERO).await, None);
        let unhooked = Some(watch::Change::Unhooked);
        assert_eq!(tick(watch::UNHOOKED_AFTER).await, unhooked);
        assert_eq!(tick(watch::UNHOOKED_AFTER).await, None);
        state.attach(&app, 1, 0).await;
        assert!(app.channels().maps(1));
        assert_eq!(tick(watch::UNHOOKED_AFTER).await, unhooked);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_tick_runs_while_a_terminal_is_open_or_a_usage_window_is_shown() {
        let dir = tempfile::tempdir().unwrap();
        let state = super::super::test_state(dir.path());
        assert!(!state.ticking().await);
        open(&state).await;
        assert!(state.ticking().await);
        state.terminals.lock().await.clear();
        assert!(!state.ticking().await);
        // A window reported is shown once sent, then ticks for its reset and pace.
        let account = state.account().unwrap().to_string_lossy().into_owned();
        let window = hive_protocol::SessionWindow {
            used_percentage: 10,
            resets_at: crate::hook::now_ms() / 1000 + 3600,
        };
        state
            .usage
            .lock()
            .await
            .report(account, Some(window), None)
            .unwrap();
        assert!(!state.ticking().await);
        state.send_usage().await;
        assert!(state.ticking().await);
    }

    /// Registers terminal `channel`'s output to `frames`, with a ring when `kept`, as `open` does.
    fn output(
        state: &State,
        channel: u32,
        frames: &mpsc::UnboundedSender<Frame>,
        kept: bool,
    ) -> terminal::Output {
        let output = terminal::Output::new(channel, frames.clone(), kept);
        let (input, _) = terminal::typing();
        state.inputs().insert(channel, (input, output.clone()));
        if kept {
            state.kept().insert(channel, place(channel, 0));
        }
        output
    }

    /// Terminal `channel`'s place, as `terminals_kept` gives it with `offset`.
    fn place(channel: u32, offset: u64) -> KeptTerminal {
        KeptTerminal {
            channel,
            cwd: format!("/r/{channel}"),
            worktree: Some("/r".into()),
            account: "Work".into(),
            offset,
        }
    }

    #[tokio::test]
    async fn only_terminals_with_a_ring_are_kept_with_their_offsets_in_channel_order() {
        let dir = tempfile::tempdir().unwrap();
        let state = super::super::test_state(dir.path());
        let (frames, _queued) = mpsc::unbounded_channel();
        // The local app's terminals: nothing to tell.
        output(&state, 1, &frames, false);
        assert_eq!(state.terminals_kept(), None);
        for channel in [9, 4] {
            let kept = output(&state, channel, &frames, true);
            assert!(kept.send(&vec![b'x'; channel as usize]).await);
        }
        let terminals = vec![place(4, 4), place(9, 9)];
        let kept = Some(Control::TerminalsKept { terminals });
        assert_eq!(state.terminals_kept(), kept);
        // One another app has (it attached it) is not offered (29.13a).
        let (app, _, _) = super::super::test_app(&state, Some(Duration::from_secs(60)));
        app.channels().map(1, 9);
        let terminals = vec![place(4, 4)];
        let kept = Some(Control::TerminalsKept { terminals });
        assert_eq!(state.terminals_kept(), kept);
    }

    #[tokio::test]
    async fn an_attach_replays_the_ring_or_says_why_it_cannot() {
        let dir = tempfile::tempdir().unwrap();
        let state = super::super::test_state(dir.path());
        let keep = Some(Duration::from_secs(60));
        let (app, mut to_app, mut replayed) = super::super::test_app(&state, keep);
        let (frames, _queued) = mpsc::unbounded_channel();
        output(&state, 1, &frames, false);
        let kept = output(&state, 2, &frames, true);
        kept.detach(&frames);
        assert!(kept.send(b"abc").await);
        // A kept one: what it wrote after `from` goes to the new connection's queue, and the
        // connection knows it by that channel from now on.
        state.attach(&app, 2, 1).await;
        let frame = replayed.try_recv().unwrap();
        assert_eq!((frame.channel, &frame.payload[..]), (2, &b"bc"[..]));
        assert!(to_app.try_recv().is_err());
        assert!(app.channels().maps(2));
        // One without a ring: refused. One no longer open: its exit.
        state.attach(&app, 1, 0).await;
        state.attach(&app, 3, 0).await;
        // One another app has: refused, and left with it.
        let (other, mut to_other, mut other_replayed) = super::super::test_app(&state, keep);
        state.attach(&other, 2, 0).await;
        assert!(other_replayed.try_recv().is_err());
        assert!(!other.channels().maps(2));
        let answers: Vec<_> = std::iter::from_fn(|| to_app.try_recv().ok())
            .map(|frame| (frame.channel, frame.to_control().unwrap()))
            .collect();
        let refused = |n: u32| Control::Error {
            message: format!("terminal {n} is not kept"),
        };
        let exited = Control::TerminalExited { code: None };
        assert_eq!(answers, [(1, refused(1)), (3, exited)]);
        let frame = to_other.try_recv().unwrap();
        assert_eq!(
            (frame.channel, frame.to_control().unwrap()),
            (2, refused(2))
        );
        assert!(replayed.try_recv().is_err());
        // A teammate's session knows no terminal by an id it did not map.
        let (control, _) = mpsc::unbounded_channel();
        let (terminal, mut guest_replayed) = mpsc::unbounded_channel();
        let guest = hive_protocol::Guest {
            name: "bob".into(),
            display: "Bob".into(),
            role: hive_protocol::ShareRole::Collaborator,
        };
        let who = Some(guest);
        let guest = Session::new(9, who, (None, None), None, control, terminal);
        state.attach(&guest, 2, 0).await;
        assert!(guest_replayed.try_recv().is_err());
        // Nor types in it, acknowledges or closes it; the owner's app does, by its id.
        let (input, mut typed) = terminal::typing();
        state.inputs().insert(5, (input, kept.clone()));
        state.input(&guest, 5, Input::Data("x".into()));
        state.ack(&guest, 5, 1);
        state.close(&guest, 5);
        assert!(typed.try_recv().is_err());
        state.input(&app, 5, Input::Data("y".into()));
        assert!(matches!(typed.try_recv(), Ok(Input::Data(bytes)) if bytes == "y"));
        // Its acknowledgement reaches the terminal's output; one of a terminal gone, nothing.
        assert!(kept.send(b"zz").await);
        state.ack(&app, 5, 2);
        state.input(&app, 6, Input::Data("lost".into()));
        state.ack(&app, 6, 1);
        // Its close ends the terminal's processes, off the frame loop (none here: nothing to
        // end).
        state.close(&app, 5);
        tokio::task::yield_now().await;
        assert!(typed.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_terminal_takes_the_channel_its_app_opens_it_on_unless_another_app_has_that_id() {
        let dir = tempfile::tempdir().unwrap();
        let state = super::super::test_state(dir.path());
        let (one, _, _) = super::super::test_app(&state, None);
        let (two, _, _) = super::super::test_app(&state, None);
        let none = HashSet::new();
        let refused = |n: u32| Err(format!("terminal {n} is already open"));
        assert_eq!(
            state.new_terminal(&one, 0, &none),
            Err("terminal channels start at 1".into())
        );
        // Free: the channel itself, as with one app.
        assert_eq!(state.new_terminal(&one, 3, &none), Ok(3));
        // Taken by the other app: the next id no terminal and no app has.
        let open = HashSet::from([1, 2]);
        two.channels().map(1, 1);
        two.channels().map(5, 7);
        assert_eq!(state.new_terminal(&one, 1, &open), Ok(8));
        // One of its own on that channel, or a kept one no app has: already open.
        assert_eq!(state.new_terminal(&two, 5, &HashSet::from([7])), refused(5));
        assert_eq!(state.new_terminal(&one, 2, &open), refused(2));
        two.channels().unmap(1);
        assert_eq!(state.new_terminal(&one, 1, &open), refused(1));
        // An id another app maps, with no terminal open (yet), or one given before: not given
        // again while the service runs (29.14a), though no terminal has it now.
        assert_eq!(state.new_terminal(&one, 7, &none), Ok(9));
        assert_eq!(state.new_terminal(&one, 3, &none), Ok(10));
        assert_eq!(state.new_terminal(&one, 11, &none), Ok(11));
        // None is left past the last id.
        assert_eq!(
            state.new_terminal(&one, u32::MAX, &HashSet::from([u32::MAX])),
            refused(u32::MAX)
        );
        two.channels().map(6, 4);
        two.channels().map(9, u32::MAX);
        assert_eq!(
            state.new_terminal(&one, 4, &HashSet::from([4])),
            Err("no terminal id is left".into())
        );
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_teammates_terminals_end_with_its_session_and_reach_no_other_session() {
        use hive_protocol::ShareRole;
        let dir = tempfile::tempdir().unwrap();
        let state = super::super::test_state(dir.path());
        let (owner, mut owner_rx, _) = super::super::test_app(&state, None);
        let (bob, _, _) = super::super::test_guest(&state, ShareRole::Collaborator, None);
        // A process leading its own session, as a terminal's shell does.
        let (_pty, pts) = terminal::open_pty().unwrap();
        let mut child = pty_process::Command::new("sleep")
            .arg("30")
            .spawn(pts)
            .unwrap();
        let pid = child.id().unwrap();
        let terminal = terminal::Terminal {
            session: i32::try_from(pid).unwrap(),
            watch: watch::Watch::default(),
            last_output: terminal::LastOutput::new(),
            claude_dir: None,
        };
        state.terminals.lock().await.insert(5, terminal);
        let (input, mut typed) = terminal::typing();
        let (frames, _) = mpsc::unbounded_channel();
        let output = terminal::Output::new(1, frames, false);
        state.inputs().insert(5, (input, output));
        bob.channels().map(1, 5);
        // His own typing reaches it; the owner's, by its id, never: nor its close.
        state.input(&bob, 1, Input::Data("mine".into()));
        assert!(matches!(typed.try_recv(), Ok(Input::Data(bytes)) if bytes == "mine"));
        state.input(&owner, 5, Input::Data("theirs".into()));
        state.close(&owner, 5);
        assert!(typed.try_recv().is_err());
        // His session ends, taken over by his app back after a drop (it was taken out of the
        // sessions first): so does his terminal, and what it says reaches nobody else.
        assert!(state.apps.remove_id(bob.id));
        let ended = super::super::app::Ended::Replaced;
        assert_eq!(state.unseat(&bob, ended).await, None);
        let ended = tokio::time::timeout(Duration::from_secs(10), child.wait()).await;
        assert!(ended.is_ok(), "still running");
        state
            .to_app(5, &Control::TerminalExited { code: None })
            .await;
        state.input(&owner, 5, Input::Data("late".into()));
        assert!(typed.try_recv().is_err());
        assert!(owner_rx.try_recv().is_err());
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_teammates_terminal_names_them_as_its_commits_author_over_the_space() {
        use hive_protocol::ShareRole;
        let dir = tempfile::tempdir().unwrap();
        let (state, _client) = crate::daemon::share::testing::guest_session(
            dir.path(),
            "bob",
            ShareRole::Collaborator,
            &[],
        )
        .await;
        let named = hive_protocol::Person {
            git_name: "Bob B".into(),
            git_email: "bob@example.com".into(),
            ..crate::daemon::share::testing::person("bob", ShareRole::Collaborator)
        };
        let sharing = crate::daemon::share::testing::on(vec![named]);
        state.share.store.set(sharing).unwrap();
        let bob = state.apps.all().into_iter().find(|s| !s.owner()).unwrap();
        let (owner, _, _) = super::super::test_app(&state, None);
        let space = SpaceEnv {
            git_name: Some("Alice".into()),
            git_email: Some("alice@example.com".into()),
            claude_account: Some("/h/.hive/accounts/work".into()),
            ..SpaceEnv::default()
        };
        // The last of each name wins, as `Command::env` sets them in turn.
        let last = |env: &[(&str, String)], name: &str| {
            let set = env.iter().rev().find(|(key, _)| *key == name);
            set.map(|(_, value)| value.clone())
        };
        let his = state.terminal_vars(&bob, &space);
        assert_eq!(last(&his, "GIT_AUTHOR_NAME").as_deref(), Some("Bob B"));
        assert_eq!(
            last(&his, "GIT_AUTHOR_EMAIL").as_deref(),
            Some("bob@example.com")
        );
        assert_eq!(last(&his, "GIT_COMMITTER_NAME").as_deref(), Some("Alice"));
        let config = last(&his, "CLAUDE_CONFIG_DIR");
        assert_eq!(config.as_deref(), Some("/h/.hive/accounts/work"));
        let hers = state.terminal_vars(&owner, &space);
        assert_eq!(last(&hers, "GIT_AUTHOR_NAME").as_deref(), Some("Alice"));
        state.end_sharing();
    }

    /// A terminal `id` opened on `session`'s channel `id`, kept (a ring), in the shared folder
    /// `cwd` as `terminals` lists it: its input's receiving end and its output.
    #[cfg(unix)]
    fn shared_terminal(
        state: &State,
        session: &Session,
        id: u32,
        cwd: &str,
    ) -> (terminal::Typed, terminal::Output) {
        let output = terminal::Output::new(id, session.terminal.clone(), true);
        let (input, typed) = terminal::typing();
        state.inputs().insert(id, (input, output.clone()));
        state.kept().insert(id, place(id, 0));
        session.channels().map(id, id);
        let entry = SharedTerminal {
            id,
            opener: "alice".into(),
            opener_name: "Alice".into(),
            driver: "alice".into(),
            driver_name: "Alice".into(),
            cwd: cwd.into(),
            worktree: Some(cwd.into()),
            cols: 80,
            rows: 24,
            account: "Default".into(),
        };
        state.listed().insert(id, entry);
        (typed, output)
    }

    /// What `rx` holds now: each control message, and how many terminal bytes.
    #[cfg(unix)]
    fn drained(rx: &mut mpsc::UnboundedReceiver<Frame>) -> (Vec<(u32, Control)>, usize) {
        let mut controls = Vec::new();
        let mut bytes = 0;
        while let Ok(frame) = rx.try_recv() {
            match frame.kind {
                hive_protocol::FrameType::Terminal => bytes += frame.payload.len(),
                _ => controls.push((frame.channel, frame.to_control().unwrap())),
            }
        }
        (controls, bytes)
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_watcher_never_takes_a_terminal_over_nor_keeps_its_driver_from_it() {
        use hive_protocol::ShareRole;
        let dir = tempfile::tempdir().unwrap();
        let state = super::super::test_state(dir.path());
        let (alice, _, _) = super::super::test_app(&state, Some(Duration::from_secs(60)));
        let (_typed, output) = shared_terminal(&state, &alice, 5, "/r");
        // Alice's app drops: the terminal is kept, its output detached.
        output.detach(&alice.terminal);
        let gone = super::super::app::Ended::Dropped;
        state.unseat(&alice, gone).await;
        // Bob watches it.
        let viewer = ShareRole::Collaborator;
        let (bob, mut to_bob, mut bob_out) = super::super::test_guest(&state, viewer, None);
        // In a shared space's worktree it was sent (29.14a).
        state.in_scope().insert(5);
        bob.sent_worktree("/r");
        state.watch_terminal(&bob, 3, (5, 0));
        assert!(matches!(
            drained(&mut to_bob).0[..],
            [(3, Control::TerminalOpened { .. })]
        ));
        // He cannot attach it on his watch's channel: it is not his to take.
        state.attach(&bob, 3, 0).await;
        let not_kept = Control::Error {
            message: "terminal 3 is not kept".into(),
        };
        assert_eq!(drained(&mut to_bob).0, [(3, not_kept)]);
        // Alice's app back: offered the terminal, which she attaches, though he watches it.
        let (back, mut to_back, mut back_out) = super::super::test_app(&state, None);
        let offered = |kept: Option<Control>| match kept {
            Some(Control::TerminalsKept { terminals }) => {
                terminals.iter().map(|t| t.channel).collect()
            }
            _ => Vec::new(),
        };
        assert_eq!(offered(state.terminals_kept()), [5]);
        assert!(offered(None).is_empty());
        state.attach(&back, 5, 0).await;
        assert!(drained(&mut to_back).0.is_empty());
        assert!(back.channels().maps(5));
        // Her output reaches her app, and his watch.
        assert!(output.send(b"ok").await);
        assert_eq!(drained(&mut back_out).1, 2);
        assert_eq!(drained(&mut bob_out).1, 2);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn watching_again_and_again_with_nothing_written_queues_one_window_in_all() {
        use hive_protocol::ShareRole;
        let dir = tempfile::tempdir().unwrap();
        let state = super::super::test_state(dir.path());
        let (alice, _, _) = super::super::test_app(&state, None);
        let (_typed, output) = shared_terminal(&state, &alice, 5, "/r");
        let chunk = vec![b'x'; 64 * 1024];
        for _ in 0..16 {
            assert!(output.send(&chunk).await);
            output.ack(u32::MAX);
        }
        let viewer = ShareRole::Viewer;
        let (bob, _, mut bob_out) = super::super::test_guest(&state, viewer, None);
        // In a shared space's worktree it was sent (29.14a).
        state.in_scope().insert(5);
        bob.sent_worktree("/r");
        let mut queued = 0;
        for channel in 1..=4 {
            state.watch_terminal(&bob, channel, (5, 0));
            queued += drained(&mut bob_out).1;
            state.unwatch_terminal(&bob, channel);
        }
        assert_eq!(queued, crate::fanout::WINDOW);
        // Written out, it is sent more.
        bob.spectating.written(1, crate::fanout::WINDOW);
        state.watch_terminal(&bob, 5, (5, 0));
        assert_eq!(drained(&mut bob_out).1, crate::fanout::WINDOW);
        // The terminal gone: its acknowledgement sends nothing, its unwatch still stops the
        // watch; once it ended, no session watches it and it is no longer listed.
        state.inputs().remove(&5);
        state.ack(&bob, 5, 10);
        assert_eq!(drained(&mut bob_out), (Vec::new(), 0));
        state.unwatch_terminal(&bob, 5);
        assert!(!bob.spectating.watches(5));
        state.watch_terminal(&bob, 6, (5, 0));
        assert!(!bob.spectating.watches(6));
        bob.spectating.start(7, (5, None));
        state.forget_terminal(5);
        assert!(!bob.spectating.watches(7) && !state.listed().contains_key(&5));
        assert!(!alice.channels().maps(5));
        // The owner's own login names her terminals; a teammate's, theirs.
        assert_eq!(state.login_of(&alice), state.owner_author().login);
        assert_eq!(state.login_of(&bob), "bob");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn no_watcher_reads_what_a_terminal_printed_before_it_was_shared() {
        use hive_protocol::ShareRole;
        let dir = tempfile::tempdir().unwrap();
        let state = super::super::test_state(dir.path());
        let (alice, _, _) = super::super::test_app(&state, None);
        let (_typed, output) = shared_terminal(&state, &alice, 5, "/r");
        assert!(output.send(b"the owner's own").await);
        output.ack(u32::MAX);
        state.floor_all();
        assert!(output.send(b"shared").await);
        let viewer = ShareRole::Viewer;
        let (bob, _, mut bob_out) = super::super::test_guest(&state, viewer, None);
        // In a shared space's worktree it was sent (29.14a).
        state.in_scope().insert(5);
        bob.sent_worktree("/r");
        state.watch_terminal(&bob, 1, (5, 0));
        let mut got = Vec::new();
        while let Ok(frame) = bob_out.try_recv() {
            got.extend_from_slice(&frame.payload);
        }
        assert_eq!(got, b"shared");
        // Asked for again from 0, still from there.
        state.unwatch_terminal(&bob, 1);
        bob.spectating.written(1, 6);
        state.watch_terminal(&bob, 2, (5, 0));
        let again: Vec<u8> = std::iter::from_fn(|| bob_out.try_recv().ok())
            .flat_map(|frame| frame.payload.to_vec())
            .collect();
        assert_eq!(again, b"shared");
        // A terminal opened while shared rings from its start.
        let fresh = terminal::Output::new(9, alice.terminal.clone(), false);
        fresh.ring_if(false);
        let (watcher, _rx) = mpsc::unbounded_channel();
        let probe = |output: &terminal::Output| {
            output.watch(
                terminal::Watcher {
                    key: 1,
                    frames: watcher.clone(),
                    channel: 1,
                    queued: Default::default(),
                },
                0,
            )
        };
        assert!(!probe(&fresh));
        fresh.ring_if(true);
        assert!(probe(&fresh));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_watchers_acknowledgement_through_the_service_makes_room_in_its_window_only() {
        use hive_protocol::ShareRole;
        let dir = tempfile::tempdir().unwrap();
        let state = super::super::test_state(dir.path());
        let (alice, _, _) = super::super::test_app(&state, None);
        let (_typed, output) = shared_terminal(&state, &alice, 5, "/r");
        let chunk = vec![b'x'; 64 * 1024];
        for _ in 0..16 {
            assert!(output.send(&chunk).await);
            output.ack(u32::MAX);
        }
        let viewer = ShareRole::Viewer;
        let (bob, _, mut bob_out) = super::super::test_guest(&state, viewer, None);
        state.in_scope().insert(5);
        bob.sent_worktree("/r");
        state.watch_terminal(&bob, 1, (5, 0));
        assert_eq!(drained(&mut bob_out).1, crate::fanout::WINDOW);
        // Written out but not acknowledged: its window is still full.
        bob.spectating.written(1, crate::fanout::WINDOW);
        assert!(output.send(&chunk).await);
        output.ack(u32::MAX);
        assert_eq!(drained(&mut bob_out).1, 0);
        // Acknowledged through the service: as much again.
        state.ack(&bob, 1, u32::try_from(crate::fanout::WINDOW).unwrap());
        assert_eq!(drained(&mut bob_out).1, crate::fanout::WINDOW);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn what_was_held_back_while_a_watchers_queue_held_some_goes_out_once_it_is_written() {
        use hive_protocol::ShareRole;
        let dir = tempfile::tempdir().unwrap();
        let state = super::super::test_state(dir.path());
        let (alice, _, _) = super::super::test_app(&state, None);
        let (_typed, output) = shared_terminal(&state, &alice, 5, "/r");
        let viewer = ShareRole::Viewer;
        let (bob, _, mut bob_out) = super::super::test_guest(&state, viewer, None);
        state.in_scope().insert(5);
        bob.sent_worktree("/r");
        state.watch_terminal(&bob, 1, (5, 0));
        assert!(output.send(b"a").await);
        assert_eq!(drained(&mut bob_out).1, 1);
        // Still queued (not written): a small chunk waits.
        assert!(output.send(b"b").await);
        assert_eq!(drained(&mut bob_out).1, 0);
        // Written: it goes out, nothing acknowledged.
        bob.spectating.written(1, 1);
        assert_eq!(drained(&mut bob_out).1, 1);
        // Written only in part: nothing more yet.
        assert!(output.send(b"cd").await);
        bob.spectating.written(1, 0);
        assert_eq!(drained(&mut bob_out).1, 0);
        // Unwatched with some still queued, then watched again on another channel, sharing that
        // count: once the old channel's is written, what the new watch held back goes out.
        state.unwatch_terminal(&bob, 1);
        state.watch_terminal(&bob, 2, (5, u64::MAX));
        assert!(output.send(b"e").await);
        assert_eq!(drained(&mut bob_out).1, 0);
        assert!(bob.spectating.holds(1) && !bob.spectating.watches(1));
        bob.spectating.written(1, 1);
        assert_eq!(drained(&mut bob_out).1, 1);
        assert!(!bob.spectating.holds(1));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_session_gone_stops_every_watch_it_had_and_names_are_display_names() {
        use hive_protocol::ShareRole;
        let dir = tempfile::tempdir().unwrap();
        let state = super::super::test_state(dir.path());
        let (alice, _, _) = super::super::test_app(&state, None);
        let (_one, one) = shared_terminal(&state, &alice, 5, "/r");
        let (_two, two) = shared_terminal(&state, &alice, 6, "/r");
        let viewer = ShareRole::Viewer;
        let (bob, _, mut bob_out) = super::super::test_guest(&state, viewer, None);
        state.in_scope().extend([5, 6]);
        bob.sent_worktree("/r");
        state.watch_terminal(&bob, 1, (5, 0));
        state.watch_terminal(&bob, 2, (6, 0));
        assert!(bob.spectating.watches(1) && bob.spectating.watches(2));
        state.unwatch_all(&bob);
        assert!(!bob.spectating.watches(1) && !bob.spectating.watches(2));
        assert!(one.send(b"x").await && two.send(b"y").await);
        assert_eq!(drained(&mut bob_out), (Vec::new(), 0));
        // A teammate is named by the Sharing list's display name, the owner by her login.
        assert_eq!(state.name_of(&bob), "Bob");
        assert_eq!(state.name_of(&alice), state.owner_author().login);
    }
}

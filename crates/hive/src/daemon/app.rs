//! The service's connections (9.20): the handshake, a hook call, and the app's frames,
//! answered in turn, with the prioritized writer to the app.

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures_util::{SinkExt, StreamExt};
use hive_protocol::{
    Control, EventKind, Frame, FrameCodec, FrameError, FrameType, HunkAction, PROTOCOL_VERSION,
    Role, SessionTarget, SpaceEnv,
};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc;
use tokio_util::codec::{FramedRead, FramedWrite};

use super::plugins::{Change, Fetch};
use super::session::{Cap, Session};
use super::{Gone, State};
use crate::VERSION;
use crate::adapter::{self, Adapter, ClaudeCode};
use crate::projects::Projects;
use crate::terminal::Input;
use crate::{
    changes, comments, dirs, file, hunks, moved, procs, review, table, table_edit, theme,
    uninstall, worktree,
};

/// Longest `hive badge` label, in characters.
const MAX_BADGE: usize = 40;

/// Longest `app_id` a `hello` may give (26.15), in bytes.
pub(super) const MAX_APP_ID: usize = 128;

/// A client whose `hello` was welcomed.
struct Client {
    role: Role,
    /// An app's link (26.15): how long its terminals are kept once it drops, and its id.
    link: super::Link,
}

/// Serves one connection: a Unix socket's, or a named pipe instance's on Windows. `peer` is the
/// process at its other end, when the system says.
pub(super) async fn connection<S>(
    stream: S,
    peer: Option<crate::resources::Id>,
    state: Arc<State>,
    app_gone: mpsc::Sender<Gone>,
) where
    S: AsyncRead + AsyncWrite + Send + 'static,
{
    let (read, write) = tokio::io::split(stream);
    let mut reader = FramedRead::new(read, FrameCodec);
    let mut writer = FramedWrite::new(write, FrameCodec);
    let Some(client) = handshake(&mut reader, &mut writer, &state).await else {
        return;
    };
    match client.role {
        Role::Hook => hook_connection(reader, writer, peer, &state).await,
        Role::App => {
            if let Some(gone) = app_connection(reader, writer, &state, client.link).await {
                let _ = app_gone.send(gone).await;
            }
        }
    }
}

/// Whether the service is shared now (29.12, `welcome.shared`); a Windows one never is (a
/// remote is Linux, Stage 26 Q5: it answers `get_sharing` and `set_sharing` as unexpected).
fn shared(state: &State) -> bool {
    #[cfg(unix)]
    return state.shared();
    #[cfg(windows)]
    return {
        let _ = state;
        false
    };
}

/// The shared service's terminals (29.14a), for a welcomed app's sidebar: none while the
/// service is not shared. Not generic, so every connection's kind runs the same code.
fn shared_terminals(state: &State, session: &Session) {
    if shared(state) {
        state.terminals_to(session);
    }
}

/// Reads the client's `Hello`; answers `Welcome`, or `VersionMismatch` (with the number of
/// terminals restarting the service would end, 26.17) and gives up.
async fn handshake<R, W>(
    reader: &mut FramedRead<R, FrameCodec>,
    writer: &mut FramedWrite<W, FrameCodec>,
    state: &State,
) -> Option<Client>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let hello = reader.next().await?.ok()?.to_control();
    let (reply, client) = match hello {
        Ok(Control::Hello {
            protocol, version, ..
        }) if protocol != PROTOCOL_VERSION || version != VERSION => (
            Control::VersionMismatch {
                protocol: PROTOCOL_VERSION,
                version: VERSION.to_owned(),
                terminals: u32::try_from(state.terminals.lock().await.len()).ok(),
            },
            None,
        ),
        Ok(Control::Hello {
            app_id: Some(id), ..
        }) if id.len() > MAX_APP_ID => (
            Control::Error {
                message: format!("an app_id is at most {MAX_APP_ID} bytes"),
            },
            None,
        ),
        Ok(Control::Hello {
            role,
            keep_secs,
            app_id,
            ..
        }) => (
            Control::Welcome {
                version: VERSION.to_owned(),
                distro: std::env::var("WSL_DISTRO_NAME").ok(),
                warning: state.warning.clone(),
                you: None,
                shared: shared(state),
            },
            Some(Client {
                role,
                link: super::Link {
                    app_id,
                    keep: keep_secs.map(super::keep_for),
                },
            }),
        ),
        _ => (
            Control::Error {
                message: "expected a hello message".to_owned(),
            },
            None,
        ),
    };
    // A hook client may already be gone after sending its event; that is fine.
    let _ = writer.send(Frame::control(0, &reply)).await;
    client
}

/// A hook connection carries exactly one event (or one `hive badge`, or `hive agents`'s
/// `list_agents`, the one it answers); the connection is closed after it.
async fn hook_connection<R, W>(
    mut reader: FramedRead<R, FrameCodec>,
    writer: FramedWrite<W, FrameCodec>,
    peer: Option<crate::resources::Id>,
    state: &Arc<State>,
) where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    // Only a prompt's says who asks (38.11), and there is none on Windows.
    let _ = peer;
    let Some(Ok(frame)) = reader.next().await else {
        return;
    };
    // Hive is being uninstalled: nothing is kept (`usage.json` would come back).
    if state.uninstalling().is_some() {
        return;
    }
    match frame.to_control() {
        Ok(Control::ListAgents) => list_agents(writer, state, LIST_TIME).await,
        // `hive plugin dev` (31.2i): its review, which the apps get too.
        Ok(Control::PluginDev { folder }) => {
            let reply = state.plugin_dev(folder).await;
            let mut writer = writer;
            let _ = writer.send(Frame::control(0, &reply)).await;
        }
        // `hive edit` (38.11): held until the user is done with the prompt.
        #[cfg(unix)]
        Ok(Control::EditPrompt { path }) => {
            let asked = super::prompts::Asked {
                terminal: frame.channel,
                path: &path,
                peer,
            };
            super::prompts::edit_prompt(state, asked, reader, writer).await;
        }
        Ok(Control::Badge { text }) => {
            let channel = frame.channel;
            // Held while sending, so a badge cannot follow the terminal's `terminal_exited`.
            let terminals = state.terminals.lock().await;
            if terminals.contains_key(&channel) {
                let text = adapter::clip(&text, MAX_BADGE);
                state.to_app(channel, &Control::Badge { text }).await;
            }
        }
        Ok(Control::StatuslineUsage {
            claude_dir,
            usage,
            week,
            session,
        }) => {
            if let Some(session) = session {
                state.session_reported(session).await;
            }
            let kept = state.usage.lock().await.report(claude_dir, usage, week);
            if let Err(err) = kept {
                eprintln!("hive: warning: cannot keep the session usage: {err}");
            }
            state.send_usage().await;
        }
        Ok(Control::Hook {
            event,
            terminal_id,
            payload,
            sent_ns,
        }) => {
            // The payload stays here: the app gets only what the service makes of it.
            let event = ClaudeCode.translate(&event, terminal_id, payload);
            // Its edit, and the files of its worktree changed since (27.5).
            tokio::task::block_in_place(|| {
                let projects = state.projects.list();
                state
                    .provenance
                    .saw(&projects, &event, crate::hook::now_ms());
            });
            let sent_ns = present(sent_ns, crate::hook::monotonic_ns());
            state.saw(&event, sent_ns).await;
            // An agent detected or ended: whether its session runs changed.
            if let EventKind::SessionStarted | EventKind::SessionEnded { .. } = event.kind {
                state.sessions_poke.notify_one();
            }
            if let EventKind::WorktreeCreated { path, .. } | EventKind::WorktreeRemoved { path } =
                event.kind
            {
                // The app's worktrees follow a `claude -w` or a subagent's worktree; listed
                // after the agent states it changed.
                let (state, places) = (state.clone(), [path, event.cwd]);
                tokio::spawn(async move {
                    let changed = tokio::task::block_in_place(|| state.hooked(&places));
                    state.worktrees_changed(changed).await;
                });
            }
        }
        _ => {}
    }
}

/// Longest a hook call's `sent_ns` may be ahead of the service's own clock.
const AHEAD_NS: u64 = 5_000_000_000;

/// A hook call's `sent_ns` as the agents apply it: one more than [`AHEAD_NS`] ahead of
/// `now_ns` (the same `CLOCK_MONOTONIC`) is forged or broken, and taken as `now_ns`, so it
/// cannot make every later event of its agent, or its background list, look older (9.17,
/// 28.8).
fn present(sent_ns: u64, now_ns: u64) -> u64 {
    if sent_ns > now_ns.saturating_add(AHEAD_NS) {
        now_ns
    } else {
        sent_ns
    }
}

/// Answers `hive agents` (28.10): every live agent, in terminal order, then `agents_listed`.
/// They are copied first, so a client that does not read never holds the agents lock; and it
/// gets `time` ([`LIST_TIME`]) to read them all.
async fn list_agents<W: AsyncWrite + Unpin>(
    mut writer: FramedWrite<W, FrameCodec>,
    state: &State,
    time: std::time::Duration,
) {
    let mut agents: Vec<_> = {
        let agents = state.agents.lock().await;
        state.listed_agents(&agents)
    };
    agents.sort_by(|a, b| (a.terminal, &a.id).cmp(&(b.terminal, &b.id)));
    let messages = agents
        .into_iter()
        .map(|agent| Control::AgentListed { agent });
    let sent = async {
        for message in messages.chain([Control::AgentsListed]) {
            writer.feed(Frame::control(0, &message)).await?;
        }
        writer.flush().await
    };
    // A client gone or too slow just gets less.
    let _ = tokio::time::timeout(time, sent).await;
}

/// How long `hive agents` has to read the agents.
const LIST_TIME: std::time::Duration = std::time::Duration::from_secs(5);

/// How an app connection's frames ended.
pub(super) enum Ended {
    /// The connection closed, or failed: a dropped link, or an app that quit without `bye`.
    Dropped,
    /// The app said `bye {end}`.
    Bye { end: bool },
    /// A new connection of the same app took over (26.15).
    Replaced,
}

/// The most apps of the owner's at once on the owner's own socket while the service is shared
/// (D29.10's two per person: two laptops); with sharing off, one, as before (29.12).
pub(super) const OWNER_APPS: usize = 2;

impl State {
    /// A new session id.
    pub(super) fn session_id(&self) -> u64 {
        self.next_session
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    /// Seats the owner's `session`, unless the owner has as many apps as `apps` already. Only
    /// the same app launch takes over a session still open (a stale one after a silent drop,
    /// 26.15), and only a remote one (`keep_secs`, both): one without it ends as the local
    /// app's does, and its terminals have no ring. False when refused.
    fn seat_owner(&self, session: &Arc<Session>, apps: usize) -> bool {
        let mut sessions = self.apps.lock();
        let same = |s: &Arc<Session>| {
            s.owner()
                && s.keep.is_some()
                && session.keep.is_some()
                && session.app_id.is_some()
                && s.app_id == session.app_id
        };
        if let Some(at) = sessions.iter().position(same) {
            let replaced = sessions.remove(at);
            replaced.close.notify_one();
        }
        if sessions.iter().filter(|s| s.owner()).count() >= apps {
            return false;
        }
        sessions.push(session.clone());
        true
    }

    fn owner_keep(&self) -> std::sync::MutexGuard<'_, Option<std::time::Duration>> {
        self.owner_keep
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// `session` ended as `ended` says: it leaves (unless it was taken over: `None` then), its
    /// files panel's watch stops, and the visible windows are counted again; how that bears on
    /// the service's life. The service ends with the owner's `bye {end: true}` or an app without
    /// `keep_secs` (#18); else its terminals are kept for the owner's keep time once no session
    /// is left (spike §4).
    pub(super) async fn unseat(self: &Arc<Self>, session: &Session, ended: Ended) -> Option<Gone> {
        // The closed terminals it held for their Undo (36.20) end now, off this path: quitting
        // never waits for them.
        let (state, held) = (self.clone(), self.holds.left(session.id));
        tokio::spawn(async move { state.end_held(held).await });
        // A teammate's terminals are no other session's, not even once it is gone (until 29.14);
        // its work in flight stops and its terminals end with it (the orchestrator's default):
        // they run as the owner, and nobody else may see them. Taken over (the same app back
        // after a drop) too: the new session starts with none.
        session.stop_work();
        // The terminals it watches stay their opener's (29.14a): it only stops watching them.
        self.unwatch_all(session);
        // The files it had open are its no more (closed at their servers once nobody has them).
        self.code.forget_session(session.id);
        // Nor the plugin views it showed (31.2h).
        self.plugin_views_gone(session);
        // The terminals it drove go back to their openers, but a dropped teammate's (29.14b), or
        // one taken over by the same app (a silent drop come back).
        let dropped = matches!(ended, Ended::Dropped | Ended::Replaced);
        self.drives_end(session, dropped).await;
        if !session.owner() {
            let mine: Vec<u32> = session.channels().mapped().collect();
            self.foreign().extend(mine.iter().copied());
            self.end_terminals(&mine).await;
        }
        // Nor are processes read for it any more (37.7).
        session.watch_resources(None);
        // Its files watch ends with it, taken over (already out of the sessions) too (29.18):
        // else its watcher and its listings would run on, outside every budget.
        if let Some(watching) = session.watching.lock().await.take() {
            watching.task.abort();
        }
        if !self.apps.remove(session) {
            return None;
        }
        // The keep time is the one the owner's app that left last gave (spike §4).
        if session.owner() {
            *self.owner_keep() = session.keep;
        }
        self.revisible();
        self.alerts_after_leaving().await;
        match (ended, session.owner(), session.keep) {
            (Ended::Bye { end: true }, true, _) | (_, true, None) => Some(Gone::End),
            _ if !self.apps.lock().is_empty() => None,
            _ => Some((*self.owner_keep()).map_or(Gone::End, Gone::Keep)),
        }
    }

    /// Whether an app window of the owner's is visible, from each of the owner's sessions' `view`
    /// (none: as it was). A teammate's says nothing: its window's visibility pauses nothing of
    /// the owner's.
    pub(super) fn revisible(&self) {
        let sessions = self.apps.all();
        let owners: Vec<_> = sessions.iter().filter(|s| s.owner()).collect();
        if !owners.is_empty() {
            let visible = owners.iter().any(|s| *s.visible.borrow());
            self.visible
                .send_if_modified(|was| std::mem::replace(was, visible) != visible);
        }
    }
}

/// Serves the owner's app until it disconnects; how that bears on the service's life. `None`
/// when the owner has as many apps connected already (refused: one, or two while shared), or a
/// new connection of this app took over.
async fn app_connection<R, W>(
    mut reader: FramedRead<R, FrameCodec>,
    writer: FramedWrite<W, FrameCodec>,
    state: &Arc<State>,
    link: super::Link,
) -> Option<Gone>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let (control_tx, control_rx) = mpsc::unbounded_channel();
    // Unbounded, but each terminal's share is bounded by what the app has not acknowledged
    // ([`terminal::Output`]), so one terminal never makes another wait to queue.
    let (terminal_tx, terminal_rx) = mpsc::unbounded_channel();
    let session = Arc::new(Session::new(
        state.session_id(),
        None,
        (link.app_id, link.keep),
        None,
        control_tx,
        terminal_tx.clone(),
    ));
    let mut writer = out(writer);
    let apps = if shared(state) { OWNER_APPS } else { 1 };
    if !state.seat_owner(&session, apps) {
        let message = Control::Error {
            message: "another app is already connected".to_owned(),
        };
        let _ = writer.send(Frame::control(0, &message)).await;
        return None;
    }
    state.presence_join(&session);
    // First after `welcome`: the terminals a dropped connection left, for the app to attach.
    // Past the queue, which may have another's message already (one of them that ended just now).
    if let Some(kept) = state.terminals_kept() {
        let _ = writer.feed(Frame::control(0, &kept)).await;
    }
    state.send_settings(&session).await;
    state.send_themes(&session).await;
    state.send_plugins(&session).await;
    shared_terminals(state, &session);
    // The owner's: from memory, nothing to list (a teammate's are sent from `share`).
    state.welcome_mentions(&session);
    // And the notes (36.12), read from their file.
    state.welcome_notes(&session);
    resync(state).await;
    // Only the first app after a restart resumes the sessions the last one left.
    let restore = std::mem::take(&mut *state.restore.pending.lock().await);
    if !restore.is_empty() {
        let sessions = restore;
        state.reply(&session, 0, &Control::RestoreSessions { sessions });
    }
    let watched = session.spectating.clone();
    let writing = write_watched(writer, control_rx, terminal_rx, (None, watched));
    let writer = tokio::spawn(writing);
    let ended = loop {
        let frame = tokio::select! {
            frame = reader.next() => frame,
            () = session.close.notified() => break Ended::Replaced,
        };
        let Some(Ok(frame)) = frame else {
            break Ended::Dropped;
        };
        if let Some(end) = app_frame(state, &session, frame).await {
            break Ended::Bye { end };
        }
    };
    writer.abort();
    if session.keep.is_some() {
        // Its terminals write on into their rings, never waiting for this app (26.15).
        for (_, output) in state.inputs().values() {
            output.detach(&terminal_tx);
        }
    }
    state.presence_leave(&session, &ended);
    state.unseat(&session, ended).await
}

/// The `editor_target` of the theme file `name` in the themes folder `dir` (`Err`: why not),
/// or of the folder itself when `name` is empty, checked as a worktree's file or folder is
/// ([`file::windows_path`]: never a bundle, nor an executable file the system might run).
fn theme_target(name: &str, dir: Result<PathBuf, String>) -> Control {
    let located = (dir.map_err(io::Error::other))
        .and_then(|dir| file::windows_path(&dir, name, false, OsStr::new("wslpath")));
    let path = match name {
        "" => "themes".to_owned(),
        name => format!("themes/{name}"),
    };
    Control::EditorTarget {
        worktree: String::new(),
        path,
        reveal: false,
        error: located.as_ref().err().map(ToString::to_string),
        windows_path: located.ok(),
    }
}

/// Removes the Claude account whose folder is `config_dir`, deleting the folder when
/// `delete_folder` (22.3): the settings then in use to every app, then why the folder could not
/// be deleted, or why nothing was removed, to `session`.
async fn remove_account(
    state: &Arc<State>,
    session: &Session,
    config_dir: &str,
    delete_folder: bool,
) {
    let using = |dir: &str| state.projects.using(dir);
    let removed = tokio::task::block_in_place(|| {
        state
            .settings
            .remove_account(config_dir, delete_folder, &using)
    });
    let (settings, why) = match removed {
        Ok((settings, why)) => (Some(settings), why),
        Err(message) => (None, Some(message)),
    };
    if let Some(settings) = settings {
        state
            .changed(session, &state.settings.message(settings))
            .await;
    }
    if let Some(message) = why {
        state.reply(session, 0, &Control::SettingsFailed { message });
    }
}

/// The `diagnostics`: waits for the user's first `PATH` (the login shell, at most
/// [`crate::wrapper::SHELL_TIMEOUT`]).
async fn diagnostics(state: &Arc<State>) -> Control {
    let claude = state.user_claude().await;
    Control::Diagnostics {
        settings_file: state.settings.file().display().to_string(),
        wrapper: state.bin_dir.join("claude").display().to_string(),
        claude: claude.map(|c| c.display().to_string()),
        // Waits for the resolution at start, if still running (at most 2 s).
        git_error: tokio::task::block_in_place(crate::git::current)
            .err()
            .as_ref()
            .map(ToString::to_string),
    }
}

/// The app's uninstall choices; `app` is removed only when it is an app bundle.
fn choice(keep_data: bool, accounts: bool, app: Option<String>) -> uninstall::Choice {
    uninstall::Choice {
        keep_data,
        accounts,
        app: uninstall::bundle(app.as_deref().map(Path::new)),
    }
}

/// What a new app, or a reloaded UI (`Resync`, 18.21), gets of the live agents and the usage.
async fn resync(state: &Arc<State>) {
    state.snapshot().await;
    state.usage.lock().await.unsent();
    state.send_usage().await;
}

/// Acts on one frame of the owner's app's `session`; `Some(end)` for its `bye {end}`, the last
/// one.
pub(super) async fn app_frame(
    state: &Arc<State>,
    session: &Arc<Session>,
    frame: Frame,
) -> Option<bool> {
    // Hive is being uninstalled: nothing more is done for the app.
    if state.uninstalling().is_some() {
        return None;
    }
    let channel = frame.channel;
    let message = match frame.kind {
        FrameType::Terminal => {
            state.input(session, channel, Input::Data(frame.payload));
            return None;
        }
        // A data frame from the app is no request: refused as an unexpected message.
        FrameType::Control | FrameType::Data => frame.to_control(),
    };
    match message {
        Ok(Control::Bye { end }) => return Some(end),
        Ok(Control::OpenTerminal {
            cwd,
            cols,
            rows,
            account,
        }) => {
            let size = (cols, rows);
            state.open(session, channel, &cwd, size, account).await;
        }
        Ok(Control::Resize { cols, rows }) => state.resize(session, channel, (cols, rows)).await,
        Ok(Control::WatchTerminal { terminal, from }) => {
            state.watch(session, channel, (terminal, from)).await;
        }
        Ok(Control::UnwatchTerminal) => state.unwatch(session, channel).await,
        Ok(Control::Ack { bytes }) => state.ack(session, channel, bytes),
        Ok(Control::AttachTerminal { from }) => state.attach(session, channel, from).await,
        Ok(Control::CloseTerminal) => state.close_terminal(session, channel).await,
        Ok(Control::HoldTerminal) => state.hold_terminal(session, channel).await,
        Ok(Control::HandOver { to, app }) => state.hand_over(session, channel, (to, app)).await,
        Ok(Control::TakeBack) => state.take_back(session, channel).await,
        Ok(Control::AskToDrive) => state.ask_to_drive(session, channel),
        Ok(Control::FindPaths { query, texts }) => {
            state.find_paths(session, channel, query, texts);
        }
        Ok(Control::WatchWorktree { path, base }) => {
            state.watch_worktree(session, Some((path, base))).await;
        }
        Ok(Control::UnwatchWorktree) => state.watch_worktree(session, None).await,
        Ok(Control::ExpandIgnored { path, folders }) => {
            state.expand_ignored(session, &path, folders).await;
        }
        Ok(Control::View {
            terminal,
            focused,
            visible,
            worktree,
            tab,
            line,
            following,
        }) => {
            // (A teammate's past its rate never comes here: `share::guest_frame`, D29.10.)
            // A tab whose path is not one presence passes on (29.15; a repository's own file
            // names may hold anything) is no tab: the rest of the view still counts.
            let checked = tab
                .as_ref()
                .is_none_or(|t| crate::presence::check_tab(t).is_ok());
            let (tab, line) = if checked { (tab, line) } else { (None, None) };
            session.visible.send_replace(visible);
            state.revisible();
            let shown = terminal.filter(|_| focused);
            session.watch(shown.and_then(|t| session.terminal_of(t)).unwrap_or(0));
            state.view().await;
            // The owner's view is where the plugins' events happen (31.2g).
            state.plugin_shown(session.owner(), worktree.clone()).await;
            let viewed = super::presence::Viewed {
                terminal,
                worktree,
                tab,
                line,
                focused,
                following,
            };
            state.viewed(session, viewed).await;
        }
        Ok(Control::AlertFor { every }) => state.alert_for(session, every).await,
        Ok(Control::MarkAgent { id, mark }) => {
            let asked = state.mark_agent(session, &id, mark, crate::hook::now_ms());
            if let Err(message) = asked.await {
                state.reply(session, 0, &Control::Error { message });
            }
        }
        // A reloaded UI asks for the settings again (`replay`): the themes follow them.
        Ok(Control::GetSettings) => {
            state.send_settings(session).await;
            state.send_themes(session).await;
            state.send_plugins(session).await;
        }
        #[cfg(unix)]
        Ok(Control::GetSharing) => {
            let reply = tokio::task::block_in_place(|| state.sharing_message());
            state.reply(session, 0, &reply);
        }
        #[cfg(unix)]
        Ok(Control::SetSharing { sharing }) => {
            let reply = tokio::task::block_in_place(|| state.set_sharing(sharing));
            // What the people taken off the list asked of the agents goes at once (36.9), with no
            // app of theirs to close.
            state.forget_unlisted().await;
            state.changed(session, &reply).await;
            // Shared now: the terminals open, for the owner's sidebars (29.14a).
            state.terminals_changed().await;
        }
        Ok(Control::Resync) => {
            // The page that showed a timeline (37.8) is gone.
            session.timeline().close();
            resync(state).await;
            // A reloaded UI cleared its lists with the welcome replayed: the mentions (29.17; the
            // owner's are from memory, a teammate's `resync` is answered in `share`), the notes
            // (36.12, from their file); and who drives each shared terminal it has (29.14b).
            state.resynced(session);
        }
        Ok(Control::SetSettings { settings }) => {
            // A plugin's theme is a theme once the plugins are read (31.2c).
            state.plugins_settled().await;
            // Held until the theme is sent, so a reload never comes between.
            let mut themes = state.themes.lock().await;
            let appearance = state.settings.get().0.appearance;
            // A remote service has no themes: its theme settings are never checked.
            let local = state.themes_dir().is_ok();
            let missing = (local)
                .then(|| {
                    theme::folder::missing(themes.catalog(), &appearance, &settings.appearance)
                })
                .flatten();
            let using = |dir: &str| state.projects.using(dir);
            let using_gh = |dir: &str| state.projects.using_gh(dir);
            let set = || match missing {
                Some(message) => Err(message),
                None => state.settings.set_with(settings, &using, &using_gh),
            };
            let reply = match tokio::task::block_in_place(set) {
                Ok(settings) => state.settings.message(settings),
                Err(message) => Control::SettingsFailed { message },
            };
            let saved = matches!(reply, Control::Settings { .. });
            state.changed(session, &reply).await;
            // Trust, languages and limits (30.2a).
            if saved {
                state.code_settings();
                #[cfg(unix)]
                tokio::task::block_in_place(|| {
                    super::own_editor(&state.bin_dir, &state.settings);
                });
            }
            // Nothing when the theme shown is the same (a refusal changes nothing).
            state.themes_changed(&mut themes, None).await;
            drop(themes);
            // The user's own layout changes (31.2e): nothing when the layout is the same.
            if saved {
                state.relayout().await;
            }
            // An account switch shows another account's windows, also while the tick sleeps.
            state.send_usage().await;
            // A project's run scripts come first in its worktrees' scripts (23.4).
            if saved {
                state.rescript(None).await;
            }
        }
        Ok(Control::CreateAccount { name }) => {
            let reply = match tokio::task::block_in_place(|| state.settings.create_account(&name)) {
                Ok(settings) => state.settings.message(settings),
                Err(message) => Control::SettingsFailed { message },
            };
            state.changed(session, &reply).await;
        }
        Ok(Control::RemoveAccount {
            config_dir,
            delete_folder,
        }) => {
            // Off the frame loop (R32.1.1): a large account folder takes a while to delete.
            let (state, session, work) = (state.clone(), session.clone(), session.clone());
            work.spawn(async move {
                remove_account(&state, &session, &config_dir, delete_folder).await;
            });
        }
        Ok(Control::ListUninstall {
            keep_data,
            accounts,
            app,
        }) => {
            let choice = choice(keep_data, accounts, app);
            let plan = tokio::task::block_in_place(|| state.uninstall_plan(&choice));
            let list = Control::UninstallList {
                keep_data,
                accounts,
                items: plan.items,
                account_folders: plan.account_folders,
            };
            state.reply(session, 0, &list);
        }
        Ok(Control::Uninstall {
            keep_data,
            accounts,
            app,
        }) => {
            *state.uninstalling() = Some(choice(keep_data, accounts, app));
            state.ending.notify_one();
        }
        Ok(Control::OpenSettingsFile) => {
            let located = tokio::task::block_in_place(|| {
                file::windows(state.settings.ensure_file()?, OsStr::new("wslpath"))
            });
            let target = Control::EditorTarget {
                worktree: String::new(),
                path: String::new(),
                reveal: false,
                error: located.as_ref().err().map(ToString::to_string),
                windows_path: located.ok(),
            };
            state.reply(session, 0, &target);
        }
        Ok(Control::ListThemes) => {
            let [list, _] = state.themes.lock().await.messages().map(Clone::clone);
            state.reply(session, 0, &list);
        }
        Ok(Control::CreateTheme { id, name, extends }) => {
            let created = {
                let themes = state.themes.lock().await;
                tokio::task::block_in_place(|| {
                    let dir = state.themes_dir()?;
                    theme::folder::create(&dir, themes.catalog(), &id, &name, &extends)?;
                    Ok(dir)
                })
            };
            // The list first, with the new theme in it (nothing when none was written).
            state.reload_themes().await;
            let file = format!("{id}.json");
            let target = tokio::task::block_in_place(|| theme_target(&file, created));
            state.reply(session, 0, &target);
        }
        Ok(Control::OpenTheme { id }) => {
            let themes = state.themes.lock().await;
            let target = tokio::task::block_in_place(|| {
                let dir = state.themes_dir();
                let catalog = themes.catalog();
                let found =
                    dir.and_then(|dir| theme::folder::file(&dir, catalog, &id).map(|_| dir));
                theme_target(&format!("{id}.json"), found)
            });
            drop(themes);
            state.reply(session, 0, &target);
        }
        Ok(Control::OpenThemesFolder) => {
            let target = tokio::task::block_in_place(|| {
                let made = state.themes_dir().and_then(|dir| {
                    theme::folder::make(&dir).map_err(|e| e.to_string())?;
                    Ok(dir)
                });
                theme_target("", made)
            });
            state.reply(session, 0, &target);
        }
        Ok(Control::PluginInstall { from }) => state.plugin_fetch(session, Fetch::Install(from)),
        Ok(Control::PluginCheckUpdates) => state.plugin_fetch(session, Fetch::Updates),
        Ok(Control::GetPluginLog { id }) => state.reply(session, 0, &state.plugin_log(id)),
        Ok(Control::ListStoredServers) => state.reply(session, 0, &state.stored_servers()),
        Ok(Control::InstallServer { plugin }) => state.install_server(session, &plugin),
        Ok(Control::CancelServer { plugin }) => state.server_store.cancel(&plugin),
        Ok(Control::RemoveServer { plugin }) => state.remove_server(session, &plugin),
        Ok(Control::ReadPluginList { why }) => state.read_plugin_list(session, why),
        Ok(Control::InstallListed { id, shown }) => {
            state.install_listed(session, id, shown).await;
        }
        Ok(Control::CancelListed { id }) => state.cancel_listed(&id),
        Ok(Control::PluginWithdrawals {
            serial,
            withdrawals,
        }) => state.withdrawn_there(serial, withdrawals),
        Ok(Control::PluginConfirm { review }) => {
            state.plugin_change(session, Change::Confirm(review)).await;
        }
        Ok(Control::PluginCancel { review }) => {
            state.plugin_change(session, Change::Cancel(review)).await;
        }
        Ok(Control::PluginRemove { id }) => {
            state.plugin_change(session, Change::Remove(id)).await;
        }
        Ok(Control::PluginEnable { id, enabled }) => {
            state
                .plugin_change(session, Change::Enable(id, enabled))
                .await;
        }
        Ok(Control::PluginGrant {
            id,
            permission,
            granted,
        }) => {
            let grant = Change::Grant(id, permission, granted);
            state.plugin_change(session, grant).await;
        }
        // Run in the background: a command may take its plugin 30 s (31.2f).
        Ok(Control::RunPluginCommand {
            plugin,
            command,
            host,
            worktree,
        }) => {
            let (state, session) = (state.clone(), session.clone());
            let context = hive_protocol::plugin::host::PluginContext { host, worktree };
            tokio::spawn(async move {
                let named = (plugin, command);
                state.run_plugin_command(&session, named, context).await;
            });
        }
        Ok(Control::ShowPluginViews { shown }) => state.show_plugin_views(session, shown).await,
        // Run in the background: an action may take its plugin 30 s.
        Ok(Control::PluginAction {
            plugin,
            view,
            action,
            host,
            worktree,
        }) => {
            let (state, session) = (state.clone(), session.clone());
            let context = hive_protocol::plugin::host::PluginContext { host, worktree };
            tokio::spawn(async move {
                let acted = (plugin, view, action);
                state.plugin_action(&session, acted, context).await;
            });
        }
        Ok(Control::GetShared) => {
            let shared = tokio::task::block_in_place(|| {
                let instructions = state.settings.instructions();
                crate::shared::list(&state.shared_dir(), instructions)
            });
            state.reply(session, 0, &shared);
        }
        Ok(Control::ImportInstructions { config_dir }) => {
            let shared = tokio::task::block_in_place(|| {
                let instructions = state.settings.import_instructions(&config_dir);
                crate::shared::list(&state.shared_dir(), instructions)
            });
            state.reply(session, 0, &shared);
        }
        Ok(Control::OpenShared) => {
            let located = tokio::task::block_in_place(|| {
                let dir = state.shared_dir();
                crate::shared::ensure(&dir)?;
                file::windows(&dir, OsStr::new("wslpath"))
            });
            let target = Control::EditorTarget {
                worktree: String::new(),
                path: crate::shared::FOLDER.to_owned(),
                reveal: false,
                error: located.as_ref().err().map(ToString::to_string),
                windows_path: located.ok(),
            };
            state.reply(session, 0, &target);
        }
        Ok(Control::GetDiagnostics) => {
            // Off the frame loop (R32.1.1): the first one waits for the login shell.
            let (state, session, work) = (state.clone(), session.clone(), session.clone());
            work.spawn(async move {
                let diagnostics = diagnostics(&state).await;
                state.reply(&session, 0, &diagnostics);
            });
        }
        Ok(Control::ListProjects) => {
            *session.listed() = None;
            state.reply(session, 0, &state.projects.spaces_message());
            state.welcome_silences(session).await;
            // A new app, or a reloaded UI: listed afresh (e.g. a project folder moved), in turn
            // with git's registry, so an older list of it never follows this one.
            state.change_worktrees(session, |projects| {
                projects.forget();
                // A folder project `git init`ed (23.1) whose `.git` the watch missed.
                projects.settle();
                Control::Projects {
                    projects: projects.list(),
                }
            })
        }
        Ok(Control::AddProject { path }) => {
            let (state, session, work) = (state.clone(), session.clone(), session.clone());
            work.spawn(async move { state.add_project(&session, path).await });
        }
        Ok(Control::CreateProject { parent, name, git }) => {
            let (state, session, work) = (state.clone(), session.clone(), session.clone());
            work.spawn(async move { state.create_project(&session, parent, name, git).await });
        }
        Ok(Control::CreateDir { parent, name }) => {
            state.projects(session, move |_| dirs::create(parent, name))
        }
        Ok(Control::InitGit { id }) => {
            let (state, session, work) = (state.clone(), session.clone(), session.clone());
            work.spawn(async move {
                // The watch of its folder sees the `.git` made, and sends the projects.
                let init = tokio::task::block_in_place(|| state.projects.init_git(&id));
                if let Err(err) = init {
                    state.reply(&session, 0, &super::error(err));
                }
            });
        }
        Ok(Control::RemoveProject { id }) => {
            let (state, session, work) = (state.clone(), session.clone(), session.clone());
            work.spawn(async move {
                // Its closed terminals held for their Undo (36.20) end first, unless it is
                // refused whatever runs there.
                let going = tokio::task::block_in_place(|| state.projects.leaving(&id));
                if let Ok((_, worktrees)) = going {
                    let going: Vec<String> = worktrees.into_iter().chain([id.clone()]).collect();
                    state.end_held_in(&going).await;
                }
                // In turn with git's registry, whose list may still have the project.
                let _turn = state.changing.lock().await;
                let terminals = state.terminals.lock().await;
                let sessions: HashSet<i32> = terminals.values().map(|t| t.session).collect();
                drop(terminals);
                state.remove_project(&session, id, &sessions).await
            });
        }
        Ok(Control::CreateSpace { name, env }) => {
            let env = account_of(env, &state.settings);
            state
                .change_spaces(session, |s| s.create(&name, env?))
                .await
        }
        Ok(Control::UpdateSpace { id, name, env }) => {
            let env = account_of(env, &state.settings);
            state
                .change_spaces(session, |s| s.update(&id, &name, env?))
                .await
        }
        Ok(Control::DeleteSpace { id }) => {
            // One that can go leaves the Sharing list first (29.13a): its id is given again to a
            // new space. A refused delete unshares nothing.
            let deletable = state.projects.deletable(&id);
            #[cfg(unix)]
            let unshared =
                deletable.and_then(|()| tokio::task::block_in_place(|| state.unshare_space(&id)));
            #[cfg(windows)]
            let unshared = deletable;
            match unshared {
                Ok(()) => state.change_spaces(session, |s| s.delete(&id)).await,
                Err(message) => state.reply(session, 0, &Control::SpaceFailed { message }),
            }
            #[cfg(unix)]
            tokio::task::block_in_place(|| state.after_space_deleted());
        }
        Ok(Control::SilenceSpace { id, silence }) => {
            let asked = state.silence_space(session, &id, silence, crate::hook::now_ms());
            if let Err(message) = asked.await {
                state.reply(session, 0, &Control::SpaceFailed { message });
            }
        }
        Ok(Control::SelectSpace { id }) => state.change_spaces(session, |s| s.select(&id)).await,
        Ok(Control::ListGhAccounts { gh_config_dir }) => {
            state.gh_accounts(session, gh_config_dir, None)
        }
        Ok(Control::ListClaudeLogins) => state.claude_logins(session),
        Ok(Control::SwitchGhAccount {
            gh_config_dir,
            account,
        }) => state.gh_accounts(session, gh_config_dir, Some(account)),
        Ok(Control::GetGhIdentity {
            gh_config_dir,
            account,
        }) => state.gh_identity(session, gh_config_dir, account),
        Ok(Control::QuoteForAgent { id, quote }) => {
            let (state, session, work) = (state.clone(), session.clone(), session.clone());
            work.spawn(async move { state.quote_for_agent(&session, channel, id, quote).await });
        }
        Ok(Control::ShowQuote { id, quote }) => {
            let (state, session, work) = (state.clone(), session.clone(), session.clone());
            work.spawn(async move {
                let text = state.quoted(quote);
                state.reply(&session, 0, &Control::QuoteShown { id, text });
            });
        }
        Ok(
            request @ (Control::ListPulls { .. }
            | Control::OpenPull { .. }
            | Control::ActOnPull { .. }
            | Control::CreatePull { .. }
            | Control::CreateIssueWorktree { .. }
            | Control::ListRuns { .. }
            | Control::OpenRun { .. }
            | Control::OpenJobLog { .. }
            | Control::ActOnRun { .. }
            | Control::ListWorkflows { .. }
            | Control::RunWorkflow { .. }),
        ) => state.github(session, request),
        Ok(
            request @ (Control::StageFiles { .. }
            | Control::Commit { .. }
            | Control::GetPushTarget { .. }
            | Control::Push { .. }),
        ) => state.git(session, request),
        Ok(Control::ListHunks { worktree, path }) => state.projects(session, move |projects| {
            hunks::answer(projects, worktree, path, None)
        }),
        Ok(Control::ApplyHunk {
            worktree,
            path,
            ask,
        }) if ask.action == HunkAction::Discard => {
            state.discard_hunk(session, (worktree, path), ask)
        }
        Ok(Control::ApplyHunk {
            worktree,
            path,
            ask,
        }) => state.projects(session, move |projects| {
            hunks::answer(projects, worktree, path, Some(ask))
        }),
        Ok(Control::ListBranches { project }) => state.projects(session, move |projects| {
            let (branches, error) = match projects.branches(&project) {
                Ok(branches) => (branches, None),
                Err(err) => (Default::default(), Some(err.to_string())),
            };
            Control::Branches {
                project,
                local: branches.local,
                remote: branches.remote,
                current: branches.current,
                error,
            }
        }),
        Ok(Control::ValidateWorktreeName { project, name }) => {
            state.projects(session, move |projects| {
                let error = projects.validate_worktree_name(&project, &name).err();
                let (folder, branch) = worktree::planned(&name);
                Control::WorktreeNameValidated {
                    project,
                    name,
                    folder,
                    branch,
                    error: error.map(|err| err.to_string()),
                }
            })
        }
        Ok(Control::CreateWorktree {
            project,
            name,
            base,
        }) => {
            let (state, session, work) = (state.clone(), session.clone(), session.clone());
            work.spawn(async move {
                // A remote base is fetched first, outside the turn below, as the project's
                // space's terminals would: with its identity and its GitHub account's token
                // (9.30, 13.2).
                let mut fetched = None;
                if let Some(base) = &base {
                    let space = tokio::task::block_in_place(|| state.projects.space_env(&project));
                    let mut env = crate::spaces::vars(&space);
                    if space.gh_account.is_some() {
                        let gh = state.gh().await;
                        let token = tokio::task::block_in_place(|| gh.vars(&space));
                        // Without it git asks as the user's own credentials would.
                        env.extend(token.unwrap_or_default());
                    }
                    let fetch = || state.projects.fetch_base(&project, base, &env);
                    fetched = tokio::task::block_in_place(fetch);
                }
                // As `change_worktrees`, in turn with the registry watch.
                let _turn = state.changing.lock().await;
                let create = |projects: &crate::projects::Projects| match projects.create_worktree(
                    &project,
                    &name,
                    base.as_deref(),
                ) {
                    Ok((project, created)) => Control::WorktreeCreated {
                        project,
                        path: created.path.to_string_lossy().into_owned(),
                        notes: fetched.into_iter().chain(created.notes).collect(),
                    },
                    Err(err) => Control::CreateWorktreeFailed {
                        project,
                        name,
                        message: err.to_string(),
                    },
                };
                state.answer(&session, create).await;
            });
        }
        Ok(Control::RemoveWorktree { path, force }) => {
            let of = path.clone();
            let going = move |p: &Projects| p.removable(&of).map(|()| vec![of]);
            let archiving = state.clone();
            state.change_worktrees_going(session, going, move |projects| {
                let archive = |root: &str| archiving.archive(root, &path);
                match projects.remove_worktree(&path, force, procs::Source::System, archive) {
                    Ok(project) => {
                        archiving.worktree_gone(&project.id, &path);
                        Control::WorktreeRemoved { project, path }
                    }
                    Err(err) => Control::RemoveWorktreeFailed {
                        path,
                        message: err.to_string(),
                    },
                }
            })
        }
        Ok(Control::PlanArchive { path }) => state.plan_archive(session, path),
        Ok(Control::ArchiveWorktree {
            path,
            token,
            accepted,
        }) => state.archive_worktree(session, path, token, accepted),
        Ok(Control::ListArchives) => state.list_archives(session),
        Ok(Control::PlanArchiveRestore { id }) => state.plan_archive_restore(session, id),
        Ok(Control::RestoreArchive { id, path, branch }) => {
            state.restore_archive(session, id, (path, branch));
        }
        Ok(Control::DeleteArchive { id }) => state.delete_archive(session, id),
        Ok(Control::MeasureWorktrees { project }) => state.measure_worktrees(session, project),
        Ok(Control::StopMeasuring) => {
            session.measures.next();
        }
        Ok(Control::RenameWorktree { path, name }) => {
            let (of, to) = (path.clone(), name.clone());
            let going = move |p: &Projects| p.renamable(&of, &to).map(|()| vec![of]);
            let noted = state.clone();
            state.change_worktrees_going(session, going, move |projects| {
                match projects.rename_worktree(&path, &name, procs::Source::System) {
                    Ok((project, to)) => {
                        noted.move_notes(&path, &to);
                        noted.snapshots.rename(&path, &to);
                        Control::WorktreeRenamed {
                            project,
                            from: path,
                            path: to,
                        }
                    }
                    Err(err) => Control::RenameWorktreeFailed {
                        path,
                        name,
                        message: err.to_string(),
                    },
                }
            })
        }
        Ok(Control::CreateReview { path }) => state.change_worktrees(session, move |projects| {
            match review::create(projects, &path) {
                Ok((project, created)) => Control::WorktreeCreated {
                    project,
                    path: created.path.to_string_lossy().into_owned(),
                    notes: created.notes,
                },
                Err(err) => Control::CreateWorktreeFailed {
                    project: projects
                        .holding(&path)
                        .map(|(p, _)| p.id)
                        .unwrap_or_default(),
                    name: path,
                    message: err.to_string(),
                },
            }
        }),
        Ok(Control::PlanBringBack { path }) => state.projects(session, move |projects| {
            let plan = review::plan(projects, &path);
            Control::BringBackPlan {
                path,
                error: plan.as_ref().err().map(ToString::to_string),
                plan: plan.ok(),
            }
        }),
        Ok(Control::BringBack {
            path,
            into,
            base,
            tip,
        }) => {
            // The merge commit has the space's git identity (21.5), as its terminals would.
            let space = tokio::task::block_in_place(|| state.projects.space_env(&path));
            let mut env = crate::spaces::vars(&space);
            // A teammate's merge is theirs (D29.2).
            env.extend(state.git_author(session));
            state.change_worktrees(session, move |projects| {
                let shown = review::Shown {
                    into: &into,
                    base: &base,
                    tip: &tip,
                };
                match review::bring_back(projects, &path, shown, &env) {
                    Ok((project, commits, fast_forward)) => Control::BroughtBack {
                        project,
                        path,
                        commits,
                        fast_forward,
                    },
                    Err(err) => Control::BringBackFailed {
                        path,
                        message: err.to_string(),
                    },
                }
            })
        }
        Ok(Control::DiscardReview { path, force }) => {
            let of = path.clone();
            let going = move |p: &Projects| review::discardable(p, &of).map(|()| vec![of]);
            let archiving = state.clone();
            state.change_worktrees_going(session, going, move |projects| {
                let archive = |root: &str| archiving.archive(root, &path);
                match review::discard(projects, &path, force, procs::Source::System, archive) {
                    Ok(project) => {
                        archiving.snapshots.forget(std::slice::from_ref(&path));
                        Control::WorktreeRemoved { project, path }
                    }
                    Err(err) => Control::RemoveWorktreeFailed {
                        path,
                        message: err.to_string(),
                    },
                }
            })
        }
        Ok(Control::ListChanges { path, base }) => state.list_changes(session, path, base),
        Ok(Control::ListCommits { path }) => state.projects(session, move |projects| {
            changes::commits(&projects.list(), path)
        }),
        Ok(Control::ListTurns { path }) => state.list_turns(session, path),
        Ok(Control::PlanRestore { path, from, file }) => {
            state.plan_restore(session, path, (from, file));
        }
        Ok(Control::Restore {
            path,
            from,
            file,
            token,
        }) => state.restore(session, path, (from, file), token),
        Ok(Control::UndoRestore { path, save }) => state.undo_restore(session, path, save),
        Ok(Control::MarkSeen {
            path,
            base,
            files,
            seen,
            shown,
        }) => state.mark_seen(session, (path, base), (files, seen, shown)),
        Ok(Control::ListComments { path }) => {
            state.comments(session, path, comments::Request::List)
        }
        Ok(Control::AddComment {
            path,
            file,
            from,
            to,
            body,
        }) => {
            let add = comments::Request::Add {
                file,
                lines: (from, to),
                body,
                author: state.author(session),
                ms: crate::hook::now_ms(),
            };
            state.comments(session, path, add);
        }
        Ok(Control::ResolveComment { path, id, resolved }) => {
            let by = state.asking(session);
            let resolve = comments::Request::Resolve { id, resolved, by };
            state.comments(session, path, resolve);
        }
        Ok(Control::DeleteComment { path, id }) => {
            let by = state.asking(session);
            state.comments(session, path, comments::Request::Delete { id, by });
        }
        Ok(Control::ReadMention { id }) => state.read_mention(session, id),
        Ok(Control::EditComment { path, id, body }) => {
            let by = state.asking(session);
            let ms = crate::hook::now_ms();
            let edit = comments::Request::Edit { id, body, by, ms };
            state.comments(session, path, edit);
        }
        Ok(Control::ListScripts { path }) => state.list_scripts(session, path),
        Ok(Control::ListSessions) => {
            // The accounts' folders may have changed: watched again.
            state.sessions_follow.notify_one();
            state.list_sessions(session);
        }
        Ok(Control::WhoWrote {
            worktree,
            path,
            line,
            side,
            base,
        }) => {
            let asked = crate::provenance::Asked {
                worktree,
                path,
                line,
                side,
                base,
            };
            let state2 = state.clone();
            state.sessions(session, move |projects, sessions, _| {
                let title = |id: &str, cwd: &str| {
                    let title = sessions.title(id, cwd);
                    let deleted = sessions.log(id, cwd).is_none();
                    (title, deleted)
                };
                let now = crate::hook::now_ms();
                state2.provenance.who_wrote(projects, &title, asked, now)
            })
        }
        Ok(Control::ListSessionFiles { id }) => {
            let state2 = state.clone();
            state.projects(session, move |projects| {
                let now = crate::hook::now_ms();
                state2.provenance.session_files(&projects.list(), id, now)
            })
        }
        Ok(Control::GetUsageHistory { days, all_accounts }) => {
            state.ask_usage(session, days, all_accounts);
        }
        Ok(Control::GetResumeCard { id }) => state.resume_card(session, id),
        Ok(Control::WatchTimeline { id, turn }) => state.watch_timeline(session, id, turn).await,
        Ok(Control::UnwatchTimeline) => session.timeline().close(),
        #[cfg(unix)]
        Ok(Control::SetPrompt { prompt, content }) => state.set_prompt(session, prompt, content),
        #[cfg(unix)]
        Ok(Control::ClosePrompt { prompt, content }) => {
            state.close_prompt(session, prompt, content);
        }
        Ok(Control::SetNote { target, text }) => state.set_note(session, target, text),
        Ok(Control::WatchResources) => state.watch_resources(session),
        Ok(Control::UnwatchResources) => session.watch_resources(None),
        Ok(Control::EndProcess { pid, started }) => state.end_process(session, pid, started),
        Ok(Control::LocateSession { id, target }) => {
            state.sessions(session, move |projects, sessions, _| {
                let wslpath = OsStr::new("wslpath");
                let located = sessions
                    .find(projects, &id)
                    .and_then(|session| match target {
                        SessionTarget::Log => file::windows(Path::new(&session.log), wslpath),
                        // The log's `cwd` is untrusted: checked as a worktree's folder is (9.10).
                        SessionTarget::Folder => {
                            // Checked to open: the app may open or reveal it.
                            file::windows_path(Path::new(&session.cwd), "", false, wslpath)
                        }
                    });
                Control::SessionLocated {
                    id,
                    target,
                    error: located.as_ref().err().map(ToString::to_string),
                    windows_path: located.ok(),
                }
            })
        }
        Ok(Control::DeleteSession { id }) => {
            let noted = state.clone();
            state.sessions(session, move |projects, sessions, running| {
                // A running session keeps writing its log.
                let deleted = if running.contains(&id) {
                    Err(io::Error::other("the session is running: end it first"))
                } else {
                    // Its tokens stay (37.10): counted first, or said to be missing.
                    let found = sessions.find(projects, &id);
                    found.and_then(|session| {
                        noted.counted_first(&session.log, || sessions.delete(projects, &id))
                    })
                };
                match deleted {
                    Ok(()) => {
                        noted.forget_note(&id);
                        Control::SessionDeleted { id }
                    }
                    Err(err) => Control::DeleteSessionFailed {
                        id,
                        message: err.to_string(),
                    },
                }
            })
        }
        Ok(Control::MoveSession { id, config_dir }) => {
            let known = state.settings.account_dirs();
            let procs = state.clone();
            state.sessions(session, move |projects, sessions, mut running| {
                // Only into an account's folder; and a session running outside Hive too keeps
                // writing its log (#20).
                let moved = match &config_dir {
                    Some(dir) if !known.contains(dir) => {
                        Err(io::Error::other(format!("{dir} is not a Claude account")))
                    }
                    _ => {
                        let records = sessions.records();
                        running.extend(procs::claude_sessions(procs.procs(), &records));
                        let dir = config_dir.as_deref();
                        // What it used so far is the account's it leaves (37.10).
                        let files = &crate::sessions::System;
                        let to = || sessions.move_to(projects, &id, dir, &running, files);
                        let found = sessions.resumable(projects, &id);
                        found.and_then(|session| procs.counted_first(&session.log, to))
                    }
                };
                match moved {
                    Ok(()) => Control::SessionMoved { id, config_dir },
                    Err(err) => Control::MoveSessionFailed {
                        id,
                        message: err.to_string(),
                    },
                }
            })
        }
        Ok(Control::ResumeSession {
            id,
            fork,
            account,
            typed,
            cols,
            rows,
        }) => {
            let size = (cols, rows);
            let resume = super::Resume {
                id,
                fork,
                typed,
                account,
                size,
            };
            state.resume_session(session, channel, resume);
        }
        Ok(Control::ListDirs {
            path,
            windows,
            hidden,
        }) => state.projects(session, move |_| {
            let home = std::env::var_os(dirs::HOME).map(PathBuf::from);
            dirs::answer(path, windows, hidden, home.as_deref(), &dirs::WINDOWS)
        }),
        Ok(Control::CodeOpen {
            worktree,
            path,
            text,
        }) => state.code_open(session, (worktree, path), text).await,
        Ok(Control::CodeEdit {
            worktree,
            path,
            seq,
            changes,
        }) => {
            // One that does not fit is the editor's bug, never answered (the file is closed at
            // its server until opened again).
            let edit = || {
                state
                    .code
                    .edit(session.id, (&worktree, &path), seq, &changes)
            };
            let _ = tokio::task::block_in_place(edit);
        }
        Ok(Control::CodeClose { worktree, path }) => state.code.close(session.id, &worktree, &path),
        Ok(Control::RestartCodeServer { worktree, language }) => {
            state.code_restart(session, worktree, language);
        }
        Ok(Control::TrustProject {
            project,
            language,
            allowed,
        }) => {
            state
                .trust_project(session, (project, language), allowed)
                .await;
        }
        Ok(Control::ShowCodeErrors { worktree, language }) => {
            state.code.show_errors(&worktree, &language)
        }
        Ok(Control::DismissCodeOffer { language }) => state.code.dismiss_offer(&language),
        Ok(Control::ListCodeLanguages) => state.list_code_languages(session),
        Ok(Control::GetCodeLog { worktree, language }) => {
            state.reply(session, 0, &state.code.log(&worktree, &language));
        }
        Ok(Control::ListCodeServers) => state.list_code_servers(session),
        Ok(Control::Hover {
            id,
            worktree,
            path,
            seq,
            at,
        }) => state.hover(session, id, (worktree, path), seq, at),
        Ok(Control::FindOccurrences {
            id,
            worktree,
            path,
            seq,
            at,
        }) => state.find_occurrences(session, (id, seq, at), (worktree, path)),
        Ok(Control::FindReferences {
            id,
            worktree,
            path,
            seq,
            at,
            symbol,
        }) => state.find_references(session, (id, seq, at), (worktree, path), symbol),
        Ok(Control::FindDefinition {
            id,
            worktree,
            path,
            seq,
            at,
        }) => state.find_definition(session, (id, seq, at), (worktree, path)),
        // Any of the session's code queries (30.2b–30.4c): one id space, one way to end them.
        Ok(Control::CancelQuery { id }) => state.code.cancel((session.id, id)),
        Ok(Control::Outline {
            id,
            worktree,
            path,
            seq,
        }) => state.outline(session, (id, seq), (worktree, path)),
        Ok(Control::Complete {
            id,
            worktree,
            path,
            seq,
            at,
            explicit,
        }) => state.complete(session, (id, seq, at), (worktree, path), explicit),
        Ok(Control::ResolveCompletion {
            id,
            worktree,
            path,
            seq,
            completion,
            index,
        }) => state.resolve_completion(session, (id, seq), (worktree, path), (completion, index)),
        Ok(Control::SearchFiles { worktree, query }) => state.search(session, worktree, query),
        // A definition's file outside the worktree (30.3, Q5): only one named to this session.
        Ok(Control::OpenFile { worktree, path, .. })
            if std::path::Path::new(&path).is_absolute() =>
        {
            state.open_external(session, worktree, path);
        }
        Ok(Control::OpenFile {
            worktree,
            path,
            base,
            since_seen,
        }) => {
            let reading = state.clone();
            // Only the owner's marks keep a text (37.12): anyone else gets the diff's base.
            let since_seen = since_seen && session.owner();
            state.projects(session, move |projects| {
                let seen = since_seen.then_some(&reading.seen);
                file::answer::open(projects, &reading.snapshots, worktree, path, &base, seen)
            })
        }
        Ok(Control::GetMoved {
            worktree,
            path,
            base,
        }) => {
            state.moved(session, move |projects, snapshots| {
                moved::read::answer(projects, snapshots, (worktree, path), &base)
            });
        }
        Ok(Control::ReadFile {
            id,
            token,
            path,
            offset,
            len,
        }) => state.read_file(session, (id, token, path), (offset, len)),
        Ok(Control::OpenTable { worktree, path }) => state.projects(session, move |projects| {
            table::answer(projects, worktree, path)
        }),
        Ok(Control::EditTable {
            worktree,
            path,
            content,
            edit,
        }) => state.projects(session, move |projects| {
            table_edit::answer(projects, worktree, path, &content, edit)
        }),
        Ok(Control::SaveFile {
            worktree,
            path,
            content,
            version,
        }) => {
            let saving = state.clone();
            state.projects(session, move |projects| {
                let saved =
                    file::answer::save(projects, worktree, path, &content, version.as_deref());
                // The lines the user changed are the user's (27.5).
                if let Control::FileSaved { worktree, path, .. } = &saved {
                    let now = crate::hook::now_ms();
                    saving
                        .provenance
                        .saved(&projects.list(), worktree, path, now);
                    // The plugins that asked hear of it (31.2g).
                    let (worktree, path) = (worktree.clone(), path.clone());
                    tokio::spawn(async move { saving.plugin_saved(worktree, path).await });
                }
                saved
            })
        }
        Ok(Control::CreateFile {
            worktree,
            folder,
            name,
        }) => state.projects(session, move |projects| {
            file::answer::create(projects, worktree, &folder, &name)
        }),
        Ok(Control::CreateFolder {
            worktree,
            folder,
            name,
        }) => state.projects(session, move |projects| {
            file::answer::create_folder(projects, worktree, &folder, &name)
        }),
        Ok(Control::RenameFile {
            worktree,
            path,
            name,
        }) => state.projects(session, move |projects| {
            file::answer::rename(projects, worktree, path, &name)
        }),
        Ok(Control::MoveFile {
            worktree,
            path,
            folder,
        }) => state.projects(session, move |projects| {
            file::answer::move_to(projects, worktree, path, &folder)
        }),
        Ok(Control::DeleteFile { worktree, path }) => state.projects(session, move |projects| {
            file::answer::delete(projects, worktree, path)
        }),
        Ok(Control::OpenInEditor {
            worktree,
            path,
            reveal,
        }) => state.projects(session, move |projects| {
            file::answer::editor(projects, worktree, path, reveal)
        }),
        _ => {
            let message = "unexpected message from the app".to_owned();
            state.reply(session, channel, &Control::Error { message });
        }
    }
    None
}

/// A space's environment whose Claude account (22.5) is one of the settings' accounts' folders
/// or the default one, and whose GitHub account is in `gh`'s own config or one of the
/// settings' gh config folders (24.13); another folder is refused.
fn account_of(env: SpaceEnv, settings: &crate::settings::Store) -> Result<SpaceEnv, String> {
    if let Some(dir) = &env.claude_account
        && !settings.account_dirs().contains(dir)
    {
        return Err(format!("No Claude account has the folder {dir}"));
    }
    // As the settings keep it (22.2): `/x/` is `/x`; a blank one is `gh`'s own config
    // (`spaces::check_env`).
    let kept = crate::spaces::gh_dir(&env).map(|dir| crate::spaces::trimmed(dir.trim()));
    if let Some(dir) = kept.filter(|dir| !dir.is_empty())
        && !settings.gh_dirs().iter().any(|d| d == dir)
    {
        return Err(format!(
            "{dir} is not a gh config folder of Settings → Accounts: add it there first"
        ));
    }
    Ok(env)
}

/// A connection's writing half, boxed: one writer for every kind of stream (so line coverage
/// counts one instantiation).
pub(super) type Out = FramedWrite<std::pin::Pin<Box<dyn AsyncWrite + Send>>, FrameCodec>;

/// `writer` boxed as [`Out`].
pub(super) fn out<W: AsyncWrite + Send + 'static>(writer: FramedWrite<W, FrameCodec>) -> Out {
    let boxed: std::pin::Pin<Box<dyn AsyncWrite + Send>> = Box::pin(writer.into_inner());
    FramedWrite::new(boxed, FrameCodec)
}

/// A queue of frames for a connection's writer.
type Queue = mpsc::UnboundedReceiver<Frame>;

/// How long the last message to an app dropped past its cap may take to write.
const LAST_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// Writes queued frames, always draining control frames before terminal frames. Terminal
/// frames wait in one queue per terminal, taken in turn (9.19): a keystroke's echo waits for
/// at most one frame of each other terminal, however much a flooding one has queued.
///
/// With `limits` (a teammate's session, D29.10), what comes is taken while a frame is being
/// written, so everything waiting is counted: past its cap, or once told to stop (its rate), the
/// rest is dropped, the app is told why (`limit`, within [`LAST_WAIT`]) and writing ends, which
/// ends the session. The others never wait on it.
#[cfg(test)]
pub(super) async fn write_prioritized(
    writer: Out,
    control: mpsc::UnboundedReceiver<Frame>,
    terminal: mpsc::UnboundedReceiver<Frame>,
    limits: Option<Limits>,
) {
    let watched = Arc::default();
    write_watched(writer, control, terminal, (limits, watched)).await;
}

/// [`write_prioritized`], counting down what it writes of each terminal the session watches
/// (`watched`, 29.14a): the count its fan-out is told is still queued.
pub(super) async fn write_watched(
    mut writer: Out,
    mut control: mpsc::UnboundedReceiver<Frame>,
    mut terminal: mpsc::UnboundedReceiver<Frame>,
    (limits, watched): (Option<Limits>, Arc<super::session::Watched>),
) {
    let (cap, mut stop) = match limits {
        Some(Limits { cap, stop }) => (Some(cap), Some(stop)),
        None => (None, None),
    };
    let mut queued = Queued::default();
    loop {
        queued.take(&mut control, &mut terminal);
        let over = queued.over(cap);
        let next = match (over, queued.next()) {
            (Some(why), _) => Err(why),
            (None, Some(frame)) => Ok(frame),
            (None, None) => tokio::select! {
                biased;
                why = stopped(&mut stop), if stop.is_some() => Err(why),
                Some(frame) = control.recv() => Ok(frame),
                Some(frame) = terminal.recv() => Ok(frame),
                else => return,
            },
        };
        let frame = match next {
            Ok(frame) => frame,
            Err(why) => return last(writer, why, (control, terminal)).await,
        };
        let terminal_bytes = (frame.kind == FrameType::Terminal).then_some(frame.channel);
        let length = frame.payload.len();
        let sent = {
            let send = writer.send(frame);
            tokio::pin!(send);
            loop {
                tokio::select! {
                    biased;
                    sent = &mut send => break Ok(sent),
                    why = stopped(&mut stop) => break Err(why),
                    Some(frame) = control.recv(), if cap.is_some() => queued.control(frame),
                    Some(frame) = terminal.recv(), if cap.is_some() => queued.turns.push(frame),
                }
                if let Some(why) = queued.over(cap) {
                    break Err(why);
                }
            }
        };
        match sent {
            Err(why) => return last(writer, why, (control, terminal)).await,
            // Nothing was written: the app misses this message, not every later one.
            Ok(Err(FrameError::Oversized(len))) => {
                eprintln!("hive: warning: dropped a {len}-byte message to the app");
            }
            Ok(Err(_)) => return,
            Ok(Ok(())) => {}
        }
        if let Some(channel) = terminal_bytes {
            watched.written(channel, length);
        }
    }
}

/// A teammate's writer's limits (D29.10): its queue's cap, and why its session was dropped
/// otherwise (its rate), when it is.
pub(super) struct Limits {
    pub(super) cap: Cap,
    pub(super) stop: mpsc::UnboundedReceiver<String>,
}

/// Why the writer is told to stop; never, without `stop`, or once its sender is gone.
async fn stopped(stop: &mut Option<mpsc::UnboundedReceiver<String>>) -> String {
    let why = match stop {
        Some(stop) => stop.recv().await,
        None => None,
    };
    match why {
        Some(why) => why,
        None => std::future::pending().await,
    }
}

/// Tells an app dropped past its cap why, after what of a frame is still being written; its
/// queues are dropped first, so nothing more is queued for it meanwhile.
async fn last(mut writer: Out, why: String, queues: (Queue, Queue)) {
    drop(queues);
    let limit = Frame::control(0, &Control::Limit { message: why });
    let _ = tokio::time::timeout(LAST_WAIT, writer.send(limit)).await;
}

/// The frames waiting to be written: control frames in order, terminal frames in turns.
#[derive(Default)]
struct Queued {
    control: VecDeque<Frame>,
    /// The bytes of `control`'s frames.
    control_bytes: usize,
    turns: Turns,
}

impl Queued {
    /// Takes what is waiting in the channels.
    fn take(
        &mut self,
        control: &mut mpsc::UnboundedReceiver<Frame>,
        terminal: &mut mpsc::UnboundedReceiver<Frame>,
    ) {
        while let Ok(frame) = control.try_recv() {
            self.control(frame);
        }
        while let Ok(frame) = terminal.try_recv() {
            self.turns.push(frame);
        }
    }

    /// Queues a control frame.
    fn control(&mut self, frame: Frame) {
        self.control_bytes += frame.payload.len();
        self.control.push_back(frame);
    }

    /// The next frame to write: a control frame first.
    fn next(&mut self) -> Option<Frame> {
        match self.control.pop_front() {
            Some(frame) => {
                self.control_bytes -= frame.payload.len();
                Some(frame)
            }
            None => self.turns.next(),
        }
    }

    /// Why what waits is past `cap`, when it is.
    fn over(&self, cap: Option<Cap>) -> Option<String> {
        let cap = cap?;
        let frames = self.control.len() + self.turns.frames;
        cap.over(frames, self.control_bytes + self.turns.bytes)
    }
}

/// Terminal frames by terminal, handed out one terminal after the other.
#[derive(Default)]
struct Turns {
    queues: BTreeMap<u32, VecDeque<Frame>>,
    /// The terminal whose frame went last.
    last: u32,
    /// How many frames, and bytes, wait.
    frames: usize,
    bytes: usize,
}

impl Turns {
    fn push(&mut self, frame: Frame) {
        self.frames += 1;
        self.bytes += frame.payload.len();
        self.queues
            .entry(frame.channel)
            .or_default()
            .push_back(frame);
    }

    /// The next frame of the first terminal after the last one served, wrapping around.
    fn next(&mut self) -> Option<Frame> {
        let after = (
            std::ops::Bound::Excluded(self.last),
            std::ops::Bound::Unbounded,
        );
        let first = || self.queues.keys().next();
        let channel = *self
            .queues
            .range(after)
            .next()
            .map(|(c, _)| c)
            .or_else(first)?;
        let queue = self.queues.get_mut(&channel)?;
        let frame = queue.pop_front()?;
        if queue.is_empty() {
            self.queues.remove(&channel);
        }
        self.last = channel;
        self.frames -= 1;
        self.bytes -= frame.payload.len();
        Some(frame)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::Instant;

    use hive_protocol::AgentEvent;

    use super::super::test_state;
    use super::*;
    use crate::states::Agent;

    #[test]
    fn a_hook_stamped_in_the_future_is_taken_as_now() {
        let now = 1_000_000_000_000;
        assert_eq!(present(now - 1, now), now - 1);
        assert_eq!(present(now + AHEAD_NS, now), now + AHEAD_NS);
        assert_eq!(present(now + AHEAD_NS + 1, now), now);
        assert_eq!(present(u64::MAX, now), now);
        assert_eq!(present(u64::MAX, u64::MAX - 1), u64::MAX);
        assert_eq!(AHEAD_NS, 5_000_000_000);
    }

    #[tokio::test]
    async fn control_frames_are_written_before_queued_terminal_frames() {
        let (control_tx, control_rx) = mpsc::unbounded_channel();
        let (terminal_tx, terminal_rx) = mpsc::unbounded_channel();
        terminal_tx.send(Frame::terminal(1, "out")).unwrap();
        terminal_tx.send(Frame::terminal(1, "more")).unwrap();
        control_tx
            .send(Frame::control(0, &Control::CloseTerminal))
            .unwrap();
        drop((control_tx, terminal_tx));

        let (client, server) = tokio::io::duplex(1024);
        write_prioritized(
            out(FramedWrite::new(server, FrameCodec)),
            control_rx,
            terminal_rx,
            None,
        )
        .await;
        let frames: Vec<Frame> = FramedRead::new(client, FrameCodec)
            .map(Result::unwrap)
            .collect()
            .await;
        assert_eq!(
            frames,
            vec![
                Frame::control(0, &Control::CloseTerminal),
                Frame::terminal(1, "out"),
                Frame::terminal(1, "more"),
            ]
        );
    }

    #[tokio::test]
    async fn terminals_take_turns_to_be_written() {
        let (_control_tx, control_rx) = mpsc::unbounded_channel();
        let (terminal_tx, terminal_rx) = mpsc::unbounded_channel();
        for frame in [(2, "a1"), (2, "a2"), (2, "a3"), (1, "b1"), (u32::MAX, "c1")] {
            terminal_tx.send(Frame::terminal(frame.0, frame.1)).unwrap();
        }
        let (client, server) = tokio::io::duplex(1024);
        let writer = FramedWrite::new(server, FrameCodec);
        tokio::spawn(write_prioritized(
            out(writer),
            control_rx,
            terminal_rx,
            None,
        ));
        let mut read = FramedRead::new(client, FrameCodec);
        let time = std::time::Duration::from_secs(5);
        let mut next = async || tokio::time::timeout(time, read.next()).await.unwrap();
        let mut next = async || next().await.unwrap().unwrap().payload;
        // The first after the lowest channel, wrapping around after the highest.
        for want in ["b1", "a1", "c1", "a2", "a3"] {
            assert_eq!(next().await, want);
        }
        // Frames queued after the others emptied are written as they come.
        terminal_tx.send(Frame::terminal(5, "d1")).unwrap();
        assert_eq!(next().await, "d1");
    }

    #[tokio::test]
    async fn a_frame_too_big_to_write_is_dropped_and_writing_goes_on() {
        let (control_tx, control_rx) = mpsc::unbounded_channel();
        let (terminal_tx, terminal_rx) = mpsc::unbounded_channel();
        let huge = Frame {
            kind: FrameType::Control,
            channel: 0,
            payload: bytes::Bytes::from(vec![b' '; hive_protocol::MAX_PAYLOAD + 1]),
        };
        control_tx.send(huge).unwrap();
        control_tx
            .send(Frame::control(0, &Control::CloseTerminal))
            .unwrap();
        drop((control_tx, terminal_tx));
        let (client, server) = tokio::io::duplex(1024);
        write_prioritized(
            out(FramedWrite::new(server, FrameCodec)),
            control_rx,
            terminal_rx,
            None,
        )
        .await;
        let frames: Vec<Frame> = FramedRead::new(client, FrameCodec)
            .map(Result::unwrap)
            .collect()
            .await;
        assert_eq!(frames, vec![Frame::control(0, &Control::CloseTerminal)]);
    }

    #[tokio::test]
    async fn writer_stops_when_the_peer_is_gone() {
        let (control_tx, control_rx) = mpsc::unbounded_channel();
        let (_terminal_tx, terminal_rx) = mpsc::unbounded_channel::<Frame>();
        control_tx.send(Frame::terminal(1, "x")).unwrap();
        let (client, server) = tokio::io::duplex(64);
        drop(client);
        // Returns instead of looping forever even though the queues stay open.
        let writer = write_prioritized(
            out(FramedWrite::new(server, FrameCodec)),
            control_rx,
            terminal_rx,
            None,
        );
        let finished = tokio::time::timeout(std::time::Duration::from_secs(5), writer).await;
        assert!(finished.is_ok());
    }

    /// A teammate's writer's limits, and the sender that stops it.
    #[cfg(unix)]
    fn guest_limits() -> (Limits, mpsc::UnboundedSender<String>) {
        let (stop_tx, stop) = mpsc::unbounded_channel();
        let cap = super::super::session::GUEST_CAP;
        (Limits { cap, stop }, stop_tx)
    }

    /// Every frame `client` reads until the writer's end closes it.
    #[cfg(unix)]
    async fn all_read(client: tokio::io::DuplexStream) -> Vec<Frame> {
        let read = FramedRead::new(client, FrameCodec)
            .map(Result::unwrap)
            .collect();
        tokio::time::timeout(std::time::Duration::from_secs(10), read)
            .await
            .unwrap()
    }

    #[test]
    fn what_waits_is_counted_as_it_comes_and_goes() {
        let cap = |frames, bytes| Some(Cap { frames, bytes });
        let mut queued = Queued::default();
        queued.control(Frame::data(0, vec![0; 10]));
        queued.control(Frame::data(0, vec![0; 20]));
        queued.turns.push(Frame::terminal(1, vec![0; 5]));
        queued.turns.push(Frame::terminal(2, vec![0; 7]));
        assert_eq!(
            (
                queued.control_bytes,
                queued.turns.frames,
                queued.turns.bytes
            ),
            (30, 2, 12)
        );
        // 4 frames, 42 bytes: past a cap of 41 bytes or 3 frames, not at 42 and 4.
        assert!(queued.over(cap(4, 42)).is_none());
        assert!(queued.over(cap(4, 41)).is_some());
        assert!(queued.over(cap(3, 42)).is_some());
        assert!(queued.over(None).is_none());
        // A control frame written: 3 frames, 32 bytes.
        assert_eq!(queued.next().unwrap().payload.len(), 10);
        assert_eq!(queued.control_bytes, 20);
        assert!(queued.over(cap(3, 32)).is_none());
        assert!(queued.over(cap(3, 31)).is_some());
        queued.next().unwrap();
        // Then the terminals' in turns: 2 frames, 12 bytes, then 1 of 7, then none.
        assert_eq!(queued.next().unwrap().channel, 1);
        assert_eq!((queued.turns.frames, queued.turns.bytes), (1, 7));
        assert_eq!(queued.next().unwrap().channel, 2);
        assert_eq!((queued.turns.frames, queued.turns.bytes), (0, 0));
        assert!(queued.next().is_none());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_teammate_past_its_queue_gets_why_and_nothing_more() {
        let (control_tx, control_rx) = mpsc::unbounded_channel();
        let (terminal_tx, terminal_rx) = mpsc::unbounded_channel();
        // More than it may leave unread, at once: none of it is written.
        for n in 0..=super::super::session::QUEUE_FRAMES {
            let frame = if n % 2 == 0 {
                Frame::control(0, &Control::ListProjects)
            } else {
                Frame::terminal(1, "x")
            };
            let queue = if n % 2 == 0 {
                &control_tx
            } else {
                &terminal_tx
            };
            queue.send(frame).unwrap();
        }
        let (client, server) = tokio::io::duplex(1 << 20);
        let (limits, _stop) = guest_limits();
        let writer = out(FramedWrite::new(server, FrameCodec));
        let writing = write_prioritized(writer, control_rx, terminal_rx, Some(limits));
        tokio::time::timeout(std::time::Duration::from_secs(5), writing)
            .await
            .unwrap();
        let limit = Control::Limit {
            message: "left more than 1024 messages unread".into(),
        };
        assert_eq!(all_read(client).await, [Frame::control(0, &limit)]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_teammate_that_stops_reading_is_dropped_while_it_falls_behind() {
        let (control_tx, control_rx) = mpsc::unbounded_channel();
        let (_terminal_tx, terminal_rx) = mpsc::unbounded_channel();
        // A pipe far smaller than what comes, never read while it comes.
        let (client, server) = tokio::io::duplex(4096);
        let (limits, _stop) = guest_limits();
        let writer = out(FramedWrite::new(server, FrameCodec));
        let writing = tokio::spawn(write_prioritized(
            writer,
            control_rx,
            terminal_rx,
            Some(limits),
        ));
        let big = Control::Error {
            message: "x".repeat(1000),
        };
        // One at a time, the writer taking each while a frame is being written.
        let mut taken = 0;
        for _ in 0..2 * super::super::session::QUEUE_FRAMES {
            if control_tx.send(Frame::control(0, &big)).is_err() {
                break;
            }
            taken += 1;
            tokio::task::yield_now().await;
        }
        // It stopped taking them past the cap: its queue is gone, it only says why.
        assert!(control_tx.send(Frame::control(0, &big)).is_err(), "{taken}");
        assert!(taken > super::super::session::QUEUE_FRAMES, "{taken}");
        assert!(taken < super::super::session::QUEUE_FRAMES + 16, "{taken}");
        // What fit in the pipe, then why (once read).
        let reading = tokio::spawn(all_read(client));
        tokio::time::timeout(std::time::Duration::from_secs(5), writing)
            .await
            .unwrap()
            .unwrap();
        let frames = reading.await.unwrap();
        let limit = Control::Limit {
            message: "left more than 1024 messages unread".into(),
        };
        assert_eq!(frames.last(), Some(&Frame::control(0, &limit)));
        assert!(frames.len() < 16, "{}", frames.len());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_teammate_told_to_stop_gets_why_after_what_was_being_written() {
        let (control_tx, control_rx) = mpsc::unbounded_channel();
        let (_terminal_tx, terminal_rx) = mpsc::unbounded_channel();
        let (client, server) = tokio::io::duplex(64);
        let (limits, stop) = guest_limits();
        let writer = out(FramedWrite::new(server, FrameCodec));
        let writing = tokio::spawn(write_prioritized(
            writer,
            control_rx,
            terminal_rx,
            Some(limits),
        ));
        // A frame larger than the pipe is being written when it is told to stop.
        let big = Control::Error {
            message: "y".repeat(500),
        };
        control_tx.send(Frame::control(0, &big)).unwrap();
        control_tx.send(Frame::control(0, &big)).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let why = "sent more than 1000 messages in a second";
        stop.send(why.into()).unwrap();
        let reading = tokio::spawn(all_read(client));
        tokio::time::timeout(std::time::Duration::from_secs(5), writing)
            .await
            .unwrap()
            .unwrap();
        let limit = Control::Limit {
            message: why.into(),
        };
        let frames = reading.await.unwrap();
        // The frame begun is whole, the one after it dropped.
        assert_eq!(frames, [Frame::control(0, &big), Frame::control(0, &limit)]);
        // Idle, it stops at once too.
        let (_control_tx, control_rx) = mpsc::unbounded_channel();
        let (_terminal_tx, terminal_rx) = mpsc::unbounded_channel();
        let (client, server) = tokio::io::duplex(1024);
        let (limits, stop) = guest_limits();
        stop.send(why.into()).unwrap();
        let writer = out(FramedWrite::new(server, FrameCodec));
        write_prioritized(writer, control_rx, terminal_rx, Some(limits)).await;
        assert_eq!(all_read(client).await, [Frame::control(0, &limit)]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_writer_counts_down_what_it_writes_of_each_watched_terminal() {
        let (control_tx, control_rx) = mpsc::unbounded_channel();
        let (terminal_tx, terminal_rx) = mpsc::unbounded_channel();
        let watched = Arc::new(super::super::session::Watched::default());
        let queued = watched.start(4, (9, None));
        queued.fetch_add(10, std::sync::atomic::Ordering::Relaxed);
        terminal_tx
            .send(Frame::terminal(4, b"abcdef".to_vec()))
            .unwrap();
        terminal_tx
            .send(Frame::terminal(5, b"xyz".to_vec()))
            .unwrap();
        control_tx
            .send(Frame::control(4, &Control::UnhookedAgent))
            .unwrap();
        drop((control_tx, terminal_tx));
        let (client, server) = tokio::io::duplex(1 << 16);
        let reading = tokio::spawn(all_read(client));
        let writer = out(FramedWrite::new(server, FrameCodec));
        write_watched(writer, control_rx, terminal_rx, (None, watched)).await;
        assert_eq!(reading.await.unwrap().len(), 3);
        // Only its own channel's output, and never a control message.
        assert_eq!(queued.load(std::sync::atomic::Ordering::Relaxed), 4);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_owners_writer_has_no_cap_and_a_teammates_never_stops_unasked() {
        let (control_tx, control_rx) = mpsc::unbounded_channel();
        let (terminal_tx, terminal_rx) = mpsc::unbounded_channel();
        for _ in 0..=2 * super::super::session::QUEUE_FRAMES {
            control_tx
                .send(Frame::control(0, &Control::ListProjects))
                .unwrap();
        }
        drop((control_tx, terminal_tx));
        let (client, server) = tokio::io::duplex(1 << 20);
        let reading = tokio::spawn(all_read(client));
        write_prioritized(
            out(FramedWrite::new(server, FrameCodec)),
            control_rx,
            terminal_rx,
            None,
        )
        .await;
        assert_eq!(reading.await.unwrap().len(), 2049);
        // Through a pipe far smaller than its frames, read as it comes: every one arrives, the
        // writer waiting on each with nothing that can stop it.
        let (control_tx, control_rx) = mpsc::unbounded_channel();
        let (terminal_tx, terminal_rx) = mpsc::unbounded_channel();
        let big = Control::Error {
            message: "z".repeat(500),
        };
        for _ in 0..3 {
            control_tx.send(Frame::control(0, &big)).unwrap();
        }
        drop((control_tx, terminal_tx));
        let (client, server) = tokio::io::duplex(64);
        let reading = tokio::spawn(all_read(client));
        let writer = out(FramedWrite::new(server, FrameCodec));
        write_prioritized(writer, control_rx, terminal_rx, None).await;
        assert_eq!(reading.await.unwrap(), vec![Frame::control(0, &big); 3]);
        // A teammate's with its senders gone and nothing to stop it waits, never ends by
        // itself (its session aborts it).
        let (control_tx, control_rx) = mpsc::unbounded_channel::<Frame>();
        let (terminal_tx, terminal_rx) = mpsc::unbounded_channel();
        drop((control_tx, terminal_tx));
        let (_client, server) = tokio::io::duplex(1024);
        let (limits, _stop) = guest_limits();
        let writer = out(FramedWrite::new(server, FrameCodec));
        let writing = write_prioritized(writer, control_rx, terminal_rx, Some(limits));
        let waited = tokio::time::timeout(std::time::Duration::from_millis(100), writing).await;
        assert!(waited.is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_comment_is_written_by_who_the_session_is() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let (owner, _, _) = super::super::test_app(&state, None);
        let viewer = hive_protocol::ShareRole::Viewer;
        let (bob, _, _) = super::super::test_guest(&state, viewer, None);
        let asking = state.asking(&owner);
        let owner = state.author(&owner);
        assert_eq!(owner.login, state.share.owner());
        assert_eq!(owner.name, None);
        // Its comments of before 29.17 are the service's user's: still the owner's to edit.
        let before = comments::author().login;
        assert_eq!(asking.also, (before != owner.login).then_some(before));
        assert!(asking.owner);
        assert_eq!(state.asking(&bob).also, None);
        let his = state.author(&bob);
        assert_eq!(
            (his.login.as_str(), his.name.as_deref()),
            ("bob", Some("Bob"))
        );
    }

    #[tokio::test]
    async fn the_owner_has_one_app_or_two_while_shared_and_a_launch_takes_its_own_over() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let secs = std::time::Duration::from_secs(60);
        let keep = Some(secs);
        let owner = |app_id: Option<&str>, keep| {
            let (control, _) = mpsc::unbounded_channel();
            let (terminal, _) = mpsc::unbounded_channel();
            let link = (app_id.map(str::to_owned), keep);
            Arc::new(Session::new(
                state.session_id(),
                None,
                link,
                None,
                control,
                terminal,
            ))
        };
        let first = owner(Some("a"), keep);
        assert!(state.seat_owner(&first, 1));
        // Another app: refused with sharing off, seated while shared, then a third refused.
        let second = owner(Some("b"), keep);
        assert!(!state.seat_owner(&second, 1));
        assert!(state.seat_owner(&second, OWNER_APPS));
        assert!(!state.seat_owner(&owner(Some("c"), keep), OWNER_APPS));
        // The same launch again takes its own over (both remote): the old one is closed.
        let again = owner(Some("a"), keep);
        assert!(state.seat_owner(&again, OWNER_APPS));
        let closed =
            tokio::time::timeout(std::time::Duration::from_secs(1), first.close.notified());
        assert!(closed.await.is_ok());
        let ids: Vec<u64> = state.apps.all().iter().map(|s| s.id).collect();
        assert_eq!(ids, [second.id, again.id]);
        // Without `keep_secs` (a local app) or an id, nothing is taken over.
        for (app_id, kept) in [(Some("b"), None), (None, keep)] {
            assert!(!state.seat_owner(&owner(app_id, kept), OWNER_APPS));
        }
        // Taken over: its end says nothing of the service's life. The `get_moved` it asked is
        // waited for no more (37.16), and no other session's.
        let (asked, other) = (first.moves.next(), second.moves.next());
        assert_eq!(state.unseat(&first, Ended::Dropped).await, None);
        assert!(!first.moves.latest(asked));
        assert!(second.moves.latest(other));
        // Another app still there: nothing yet; the last one gone: kept for its time.
        assert_eq!(state.unseat(&second, Ended::Dropped).await, None);
        let keep_for = secs;
        assert_eq!(
            state.unseat(&again, Ended::Bye { end: false }).await,
            Some(Gone::Keep(keep_for))
        );
    }

    #[tokio::test]
    async fn the_owners_goodbye_or_a_local_app_ends_the_service_a_teammates_never_does() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let secs = std::time::Duration::from_secs(60);
        let keep = Some(secs);
        let seat = |who: super::super::session::Who, keep| {
            let (control, _) = mpsc::unbounded_channel();
            let (terminal, _) = mpsc::unbounded_channel();
            let session = Arc::new(Session::new(
                state.session_id(),
                who,
                (None, keep),
                None,
                control,
                terminal,
            ));
            state.apps.lock().push(session.clone());
            session
        };
        let bob = || {
            Some(hive_protocol::Guest {
                name: "bob".into(),
                display: "Bob".into(),
                role: hive_protocol::ShareRole::Collaborator,
            })
        };
        // A teammate alone, before any owner's app: once gone, the service ends.
        let guest = seat(bob(), None);
        assert_eq!(
            state.unseat(&guest, Ended::Bye { end: true }).await,
            Some(Gone::End)
        );
        // The owner's `bye {end: true}` ends it, a teammate still connected or not.
        let owner = seat(None, keep);
        *state.owner_keep() = keep;
        let guest = seat(bob(), None);
        assert_eq!(
            state.unseat(&owner, Ended::Bye { end: true }).await,
            Some(Gone::End)
        );
        // The owner gone with `keep_secs`: the teammate keeps it alive, then it is kept for
        // the owner's time; the teammate's own `bye {end: true}` ends nothing more.
        let owner = seat(None, keep);
        assert_eq!(state.unseat(&owner, Ended::Dropped).await, None);
        assert_eq!(
            state.unseat(&guest, Ended::Bye { end: true }).await,
            Some(Gone::Keep(secs))
        );
        // An owner's app without `keep_secs` (the local app) ends it as before.
        let local = seat(None, None);
        let _guest = seat(bob(), None);
        assert_eq!(state.unseat(&local, Ended::Dropped).await, Some(Gone::End));
    }

    #[tokio::test]
    async fn the_windows_are_visible_while_any_app_shows_one() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        // No app: as it was.
        state.visible.send_replace(false);
        state.revisible();
        assert!(!*state.visible.borrow());
        let (one, _, _) = super::super::test_app(&state, Some(std::time::Duration::from_secs(9)));
        let (two, _, _) = super::super::test_app(&state, Some(std::time::Duration::from_secs(9)));
        let hide = |s: &Session, v| s.visible.send_replace(v);
        state.revisible();
        assert!(*state.visible.borrow());
        hide(&one, false);
        state.revisible();
        assert!(*state.visible.borrow());
        hide(&two, false);
        state.revisible();
        assert!(!*state.visible.borrow());
        // A hidden one leaving leaves the others' say; its files panel's watch stops with it.
        hide(&two, true);
        let (open, _) = tokio::sync::watch::channel(Vec::new());
        let task = tokio::spawn(std::future::pending::<()>());
        let watched = task.abort_handle();
        *one.watching.lock().await = Some(super::super::Watching {
            path: "/r".into(),
            task,
            open,
        });
        assert_eq!(state.unseat(&one, Ended::Dropped).await, None);
        tokio::task::yield_now().await;
        assert!(watched.is_finished());
        assert!(*state.visible.borrow());
        // A teammate's session (always "visible": its `view` is refused) says nothing: the
        // owner's hidden window pauses the health check all the same (D18.11).
        let (control, _) = mpsc::unbounded_channel();
        let (terminal, _) = mpsc::unbounded_channel();
        let bob = Some(hive_protocol::Guest {
            name: "bob".into(),
            display: "Bob".into(),
            role: hive_protocol::ShareRole::Viewer,
        });
        let guest = Session::new(
            state.session_id(),
            bob,
            (None, None),
            None,
            control,
            terminal,
        );
        state.apps.lock().push(Arc::new(guest));
        hide(&two, false);
        state.revisible();
        assert!(!*state.visible.borrow());
    }

    /// The next `count` messages the app gets, with their channels.
    async fn controls<R: AsyncRead + Unpin>(
        frames: &mut FramedRead<R, FrameCodec>,
        count: usize,
    ) -> Vec<(u32, Control)> {
        let mut got = Vec::new();
        for _ in 0..count {
            let next = tokio::time::timeout(std::time::Duration::from_secs(5), frames.next());
            let frame = next.await.expect("no snapshot").unwrap().unwrap();
            got.push((frame.channel, frame.to_control().unwrap()));
        }
        got
    }

    /// `terminals_kept` is the first message after `welcome` (26.16), whatever the service tells
    /// every app as this one takes its seat.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_kept_terminals_are_told_before_what_every_app_is_told() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let place = hive_protocol::KeptTerminal {
            channel: 4,
            cwd: "/r".into(),
            worktree: None,
            account: String::new(),
            offset: 0,
        };
        state.kept().insert(4, place.clone());
        let (frames, _frames) = mpsc::unbounded_channel();
        let output = crate::terminal::Output::new(4, frames, true);
        let typing = crate::terminal::typing().0;
        #[cfg(unix)]
        let (client, server) = tokio::net::UnixStream::pair().unwrap();
        #[cfg(windows)]
        let (client, server) = tokio::io::duplex(64 * 1024);
        let (read, write) = tokio::io::split(server);
        let told = Control::AgentRemoved { id: "s".into() };
        let serving = {
            // Seated, it waits for this to list them.
            let mut inputs = state.inputs();
            inputs.insert(4, (typing, output));
            let serving = tokio::spawn({
                let state = state.clone();
                async move {
                    let reader = FramedRead::new(read, FrameCodec);
                    let link = Default::default();
                    app_connection(reader, FramedWrite::new(write, FrameCodec), &state, link).await
                }
            });
            // Looked at every 10 ms, for 10 s at most, the first look after a wait too: every line
            // runs however fast it is seated.
            let seated = (0..1000).any(|_| {
                std::thread::sleep(std::time::Duration::from_millis(10));
                !state.apps.all().is_empty()
            });
            assert!(seated, "never seated");
            state.reply(&state.apps.all()[0], 0, &told);
            serving
        };
        let (mine, theirs) = tokio::io::split(client);
        let mut frames = FramedRead::new(mine, FrameCodec);
        let kept = Control::TerminalsKept {
            terminals: vec![place],
        };
        assert_eq!(controls(&mut frames, 2).await, [(0, kept), (0, told)]);
        // The app goes: its connection ends.
        drop((frames, theirs));
        let ended = tokio::time::timeout(std::time::Duration::from_secs(10), serving).await;
        assert!(ended.expect("still connected").unwrap().is_some());
    }

    #[tokio::test]
    async fn a_client_that_does_not_read_the_agents_neither_holds_their_lock_nor_the_service() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let mut agents = HashMap::new();
        for n in 0..64u32 {
            let mut agent = Agent::new(n, Instant::now(), 0);
            agent.title = Some("a title long enough to fill the pipe".repeat(4));
            agents.insert(format!("s{n}"), agent);
        }
        *state.agents.lock().await = agents;
        // A pipe far smaller than the list, never read.
        let (client, server) = tokio::io::duplex(64);
        let time = std::time::Duration::from_millis(300);
        let started = Instant::now();
        let listing = {
            let state = state.clone();
            tokio::spawn(async move {
                list_agents(FramedWrite::new(server, FrameCodec), &state, time).await;
            })
        };
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(!listing.is_finished(), "the write waits for the client");
        assert!(
            state.agents.try_lock().is_ok(),
            "the agents lock is free while the write waits"
        );
        tokio::time::timeout(std::time::Duration::from_secs(5), listing)
            .await
            .expect("the service gives up on the client")
            .unwrap();
        assert!(started.elapsed() >= time);
        drop(client);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_connecting_app_gets_the_state_of_every_live_agent() {
        // Agents outlive an app connection only in principle (the service exits with the
        // app), so the snapshot is checked here rather than through a real daemon.
        let dir = tempfile::tempdir().unwrap();
        let mut named = Agent::new(4, Instant::now(), 0);
        named.title = Some("Named".into());
        let log = dir.path().join("s.jsonl");
        let turn =
            r#"{"type":"assistant","message":{"usage":{"input_tokens":7,"output_tokens":2}}}"#;
        std::fs::write(&log, format!("{turn}\n")).unwrap();
        let usage = Control::AgentUsage {
            id: "s".into(),
            context_tokens: 7,
            context_limit: 200_000,
            output_tokens: 2,
            model: None,
            effort: None,
        };
        let read = named.usage.read("s", &[dir.path().to_owned()], &log);
        assert_eq!(read, Some(usage.clone()));
        let cache = hive_protocol::PromptCache {
            expires_at: Some(9),
            recache_tokens: Some(7),
        };
        named.cache = Some(cache);
        let cache = Control::AgentCache {
            id: "s".into(),
            cache: Some(cache),
        };
        // A subagent working in a worktree of its own.
        let mut owning = Agent::new(5, Instant::now(), 0);
        owning.project = Some("/r".into());
        owning.worktree = Some("/r".into());
        let start = AgentEvent {
            provider: "claude-code".into(),
            terminal_id: Some("5".into()),
            session_id: Some("u".into()),
            subagent: Some(hive_protocol::Subagent {
                id: "a".into(),
                agent_type: None,
                teammate_name: None,
            }),
            cwd: Some("/r/w".into()),
            kind: EventKind::SubagentStarted,
            activity: None,
            asks: None,
            raw: serde_json::Value::Null,
        };
        owning.apply("u", &start, 0, Instant::now(), &|cwd| Some(cwd.to_owned()));
        let owning_state = owning.message("u");
        let state = test_state(dir.path());
        *state.agents.lock().await =
            HashMap::from([("s".to_owned(), named), ("u".to_owned(), owning)]);
        // The same stream types as the daemon, so no second instantiation skews line coverage
        // (measured on Linux only).
        #[cfg(unix)]
        let (client, server) = tokio::net::UnixStream::pair().unwrap();
        #[cfg(windows)]
        let (client, server) = tokio::io::duplex(64 * 1024);
        let (read, write) = tokio::io::split(server);
        let serving = tokio::spawn({
            let state = state.clone();
            async move {
                let reader = FramedRead::new(read, FrameCodec);
                let link = Default::default();
                app_connection(reader, FramedWrite::new(write, FrameCodec), &state, link).await
            }
        });
        let (mine, theirs) = tokio::io::split(client);
        let mut frames = FramedRead::new(mine, FrameCodec);
        let mut to_service = FramedWrite::new(theirs, FrameCodec);
        let got = controls(&mut frames, 16).await;
        let idle = |id: &str| Control::AgentState {
            id: id.into(),
            state: hive_protocol::AgentState::Idle,
            urgency: 1,
            pending: false,
            interrupted: false,
            alert: None,
            notify: false,
            subagents: vec![],
            activity: None,
            asks: None,
            asks_since_ms: None,
            since_ms: 0,
            background: vec![],
            kept: false,
            remind_at: None,
            quiet: false,
            stop: None,
            failed: false,
            stuck: None,
        };
        // Each agent's state; the named one's name too, and only after its state.
        let named = Control::AgentTitle {
            id: "s".into(),
            title: "Named".into(),
        };
        // Each agent's place, before its state.
        let placed = Control::AgentDetected {
            id: "u".into(),
            project: Some("/r".into()),
            worktree: Some("/r".into()),
            cwd: None,
        };
        let unplaced = Control::AgentDetected {
            id: "s".into(),
            project: None,
            worktree: None,
            cwd: None,
        };
        let check = |got: &[(u32, Control)]| {
            let at = |message: &Control| got.iter().position(|(_, m)| m == message);
            assert!(got.contains(&(4, idle("s"))), "{got:?}");
            assert!(got.contains(&(5, owning_state.clone())), "{got:?}");
            assert!(got.contains(&(4, unplaced.clone())), "{got:?}");
            assert!(got.contains(&(5, placed.clone())), "{got:?}");
            assert!(at(&unplaced) < at(&idle("s")), "{got:?}");
            assert!(at(&placed) < at(&owning_state), "{got:?}");
            // Then the worktrees subagents own.
            let owned = Control::SubagentWorktrees {
                worktrees: vec!["/r/w".into()],
            };
            assert_eq!(got.last(), Some(&(0, owned)));
            assert!(at(&named) > at(&idle("s")), "{got:?}");
            assert_eq!(got[at(&named).unwrap()].0, 4);
            // Its usage too, once known.
            assert!(at(&usage) > at(&idle("s")), "{got:?}");
            assert_eq!(got[at(&usage).unwrap()].0, 4);
            // And its prompt cache (36.17), the other agent having none.
            assert!(at(&cache) > at(&usage), "{got:?}");
            assert_eq!(got[at(&cache).unwrap()].0, 4);
        };
        // The settings come first.
        let settings = Control::Settings {
            settings: Default::default(),
            problems: Vec::new(),
        };
        assert_eq!(got[0], (0, settings.clone()));
        // Then the themes and the theme shown (30.5c): the ones last read, here never (the
        // service reads the folder with the settings in use as it starts).
        let built_ins = crate::theme::folder::Sent::default();
        let [list, theme] = built_ins.messages().map(|m| (0, m.clone()));
        // Then what Hive's list withdrew (39.12f), the plugins, their problems (31.2a), their grammars (31.2b) and the layout
        // (31.2e).
        let withdrawals = Control::PluginWithdrawals {
            serial: crate::plugins::listed::List::carried().serial,
            withdrawals: Vec::new(),
        };
        let none = crate::plugins::Sent::default();
        let [plugins, problems, grammars, layout] = none.messages().map(|m| (0, m.clone()));
        let after_settings = [
            (0, settings),
            list,
            theme,
            (0, withdrawals),
            plugins,
            problems,
            grammars,
            layout,
        ];
        assert_eq!(got[1..8], after_settings[1..]);
        check(&got[8..]);
        // A reloaded UI (18.21) gets all of it again, without the settings.
        let resync = Frame::control(0, &Control::Resync);
        to_service.send(resync).await.unwrap();
        check(&controls(&mut frames, 8).await);
        // It asks for the settings again (`replay`): the themes and plugins come with them.
        let get = Frame::control(0, &Control::GetSettings);
        to_service.send(get).await.unwrap();
        assert_eq!(controls(&mut frames, 8).await, after_settings);
        drop((frames, to_service));
        assert_eq!(serving.await.unwrap(), Some(Gone::End));
    }
}

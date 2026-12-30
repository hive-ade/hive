//! Claude's prompts open in Hive (38.11, [`crate::prompt`]): each one a `hive edit` waiting on its
//! hook-role connection and a tab in the app of the owner's that drives its terminal. The service
//! reads and saves Claude's file; the app sends the text as it is typed, so the file has it
//! whatever ends first. Never a teammate's: neither shown to one nor taken from one (`roles`).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use futures_util::{FutureExt, SinkExt, StreamExt};
use hive_protocol::{Control, Frame, FrameCodec};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::oneshot;
use tokio_util::codec::{FramedRead, FramedWrite};

use super::{Session, State};
use crate::prompt::PromptFile;
use crate::resources::Id;

/// The most prompts open at once, one a terminal; past them, the user's own editor.
const MOST: usize = 16;

/// How long after a terminal's prompt opened the next one of it may: a loop of them would keep
/// taking the keyboard.
const APART: Duration = Duration::from_millis(500);

/// The prompts open.
#[derive(Default)]
pub(super) struct Prompts {
    open: Mutex<Vec<Open>>,
    given: AtomicU64,
    /// When each terminal's last one opened, while that is less than [`APART`] ago.
    last: Mutex<Vec<(u32, Instant)>>,
}

/// What a `hive edit` asks for, and who it is.
pub(super) struct Asked<'a> {
    /// The terminal it says it runs in.
    pub terminal: u32,
    pub path: &'a str,
    /// The process that made its connection, as the system said then.
    pub peer: Option<Id>,
}

struct Open {
    id: String,
    terminal: u32,
    file: PromptFile,
    /// Told once the user is done with it.
    done: oneshot::Sender<()>,
}

impl Prompts {
    fn open(&self) -> MutexGuard<'_, Vec<Open>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes the prompt out, when it is still open.
    fn take(&self, id: &str) -> Option<Open> {
        let mut open = self.open();
        let at = open.iter().position(|prompt| prompt.id == id)?;
        Some(open.remove(at))
    }

    /// Whether `terminal`'s prompt may open at `now`: its last did not just then. Noted when so.
    fn due(&self, terminal: u32, now: Instant) -> bool {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        last.retain(|(_, at)| now.saturating_duration_since(*at) < APART);
        let due = !last.iter().any(|(of, _)| *of == terminal);
        if due {
            last.push((terminal, now));
        }
        due
    }
}

/// `hive edit`'s connection: shows the prompt it asks for and holds until the user is done, or the
/// connection ends (it was stopped, or Claude or its terminal ended).
pub(super) async fn edit_prompt<R, W>(
    state: &Arc<State>,
    asked: Asked<'_>,
    mut reader: FramedRead<R, FrameCodec>,
    mut writer: FramedWrite<W, FrameCodec>,
) where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let theirs = state.runs_in(asked.peer, asked.terminal).await;
    // It waits only so long for its answer, then opens the user's own editor: no tab for one that is
    // gone. It sends nothing more, so whatever is read is its end.
    if reader.next().now_or_never().is_some() {
        return;
    }
    let opened = tokio::task::block_in_place(|| {
        theirs.then(|| state.open_prompt(asked.terminal, asked.path, Instant::now()))
    });
    let Some((prompt, done)) = opened.flatten() else {
        let message = "this prompt is not Hive's to show".to_owned();
        let refused = Frame::control(0, &Control::Error { message });
        // It may be gone already.
        let _ = writer.send(refused).await;
        return;
    };
    // One that cannot be told is gone, which the read says.
    let _ = writer.send(Frame::control(0, &Control::PromptShown)).await;
    let closed = tokio::select! {
        biased;
        closed = done => closed.is_ok(),
        // `hive edit` sends nothing more.
        _ = reader.next() => false,
    };
    if closed {
        let _ = (writer.send(Frame::control(0, &Control::PromptClosed { prompt }))).await;
    } else if state.prompts.take(&prompt).is_some() {
        state.tell_prompt(&Control::PromptEnded { prompt });
    }
}

impl State {
    /// Whether the process `peer` runs in `terminal`: under its shell. Any program of the user's may
    /// say so of itself, and the tab it would get takes the keyboard; one that cannot be checked
    /// does not, nor does one whose pid is another process's by now. How it was started is not looked at: Claude may give it a session of its own.
    async fn runs_in(&self, peer: Option<Id>, terminal: u32) -> bool {
        let shell = (self.terminals.lock().await.get(&terminal)).map(|open| open.session);
        let (Some((pid, started)), Some(shell), Some(table)) = (peer, shell, &self.table) else {
            return false;
        };
        // Last: it was that process all along.
        crate::procs::under(&**table, pid, shell) && table.started(pid) == Some(started)
    }

    /// The owner's app that drives `terminal`, and its channel there: where the terminal's prompts
    /// show. None for one a teammate drives, one closed (held for its Undo) or one no app has.
    fn prompt_app(&self, terminal: u32) -> Option<(Arc<Session>, u32)> {
        if self.holds.has(terminal) {
            return None;
        }
        let sessions = self.apps.all();
        sessions.into_iter().find_map(|session| {
            let channel = self.channel_for(&session, terminal)?;
            let drives = session.owner() && self.drives(&session, terminal);
            drives.then_some((session, channel))
        })
    }

    /// Opens the prompt `path` in the app that drives `terminal`: its id, and what tells that the
    /// user is done. `None` when Hive is not to show it: the setting is off, no app of the owner's
    /// drives the terminal, the file is not a prompt or is open already, too many are, or the
    /// terminal has one open or had one opened right before `now`.
    fn open_prompt(
        &self,
        terminal: u32,
        path: &str,
        now: Instant,
    ) -> Option<(String, oneshot::Receiver<()>)> {
        if !self.settings.prompt_in_hive() {
            return None;
        }
        let (session, channel) = self.prompt_app(terminal)?;
        let file = PromptFile::open(path.as_ref()).ok()?;
        let content = file.text().to_owned();
        // Never one an earlier service gave, which a page may still show.
        let given = self.prompts.given.fetch_add(1, Ordering::Relaxed);
        let id = format!("{}-{given}", crate::hook::now_ms());
        let (done, closed) = oneshot::channel();
        {
            let mut open = self.prompts.open();
            let taken = |prompt: &Open| prompt.terminal == terminal || prompt.file.is(&file);
            if open.len() >= MOST || open.iter().any(taken) || !self.prompts.due(terminal, now) {
                return None;
            }
            open.push(Open {
                id: id.clone(),
                terminal,
                file,
                done,
            });
        }
        let prompt = id.clone();
        self.reply(
            &session,
            channel,
            &Control::PromptOpened { prompt, content },
        );
        Some((id, closed))
    }

    /// Shows `session` the prompts open in the terminals it drives: its page was reloaded, or it
    /// has a terminal again after its link dropped.
    pub(super) fn prompts_to(&self, session: &Session) {
        let open: Vec<_> = (self.prompts.open().iter())
            .map(|p| (p.terminal, p.id.clone(), p.file.text().to_owned()))
            .collect();
        for (terminal, prompt, content) in open {
            let app = self.prompt_app(terminal);
            if let Some((_, channel)) = app.filter(|(app, _)| app.id == session.id) {
                self.reply(session, channel, &Control::PromptOpened { prompt, content });
            }
        }
    }

    /// Answers `set_prompt`: Claude's file has the text as typed so far.
    pub(super) fn set_prompt(&self, session: &Session, prompt: String, content: String) {
        if let Some(refused) = self.save_prompt(session, prompt, Some(content)) {
            self.reply(session, 0, &refused);
        }
    }

    /// Answers `close_prompt`: Claude gets `content`, or, the changes given up, the text it came
    /// with. One not saved stays open.
    pub(super) fn close_prompt(&self, session: &Session, prompt: String, content: Option<String>) {
        if let Some(refused) = self.save_prompt(session, prompt.clone(), content) {
            return self.reply(session, 0, &refused);
        }
        if let Some(open) = self.prompts.take(&prompt) {
            // `hive edit` may have gone this very moment: the text is in the file all the same.
            let _ = open.done.send(());
        }
        self.tell_prompt(&Control::PromptClosed { prompt });
    }

    /// Saves the prompt for `session`; what to answer when it was not. Only the app that drives its
    /// terminal saves it: another of the owner's may hold an older text (its link was down).
    fn save_prompt(
        &self,
        session: &Session,
        prompt: String,
        content: Option<String>,
    ) -> Option<Control> {
        let terminal =
            (self.prompts.open().iter()).find_map(|p| (p.id == prompt).then_some(p.terminal));
        if terminal.is_some_and(|terminal| !self.drives(session, terminal)) {
            let message = "Cannot save the prompt: another app has its terminal now".to_owned();
            return Some(Control::PromptFailed { prompt, message });
        }
        let mut open = self.prompts.open();
        let Some(found) = open.iter_mut().find(|p| p.id == prompt) else {
            return Some(Control::PromptEnded { prompt });
        };
        let saved = tokio::task::block_in_place(|| found.file.save(content));
        saved.err().map(|err| Control::PromptFailed {
            prompt,
            message: format!("Cannot save the prompt: {err}"),
        })
    }

    /// Tells every app of the owner's: one that showed it before may still.
    fn tell_prompt(&self, message: &Control) {
        for session in self.apps.all().iter().filter(|s| s.owner()) {
            self.reply(session, 0, message);
        }
    }
}

#[cfg(test)]
mod tests;

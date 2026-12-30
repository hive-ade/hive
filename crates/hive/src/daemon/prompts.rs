//! Claude's prompts open in Hive (38.11, [`crate::prompt`]): each one a `hive edit` waiting on its
//! hook-role connection and a tab in the app of the owner's that drives its terminal. The service
//! reads and saves Claude's file; the app sends the text as it is typed, so the file has it
//! whatever ends first. Never a teammate's: neither shown to one nor taken from one (`roles`).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures_util::{SinkExt, StreamExt};
use hive_protocol::{Control, Frame, FrameCodec};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::oneshot;
use tokio_util::codec::{FramedRead, FramedWrite};

use super::{Session, State};
use crate::prompt::PromptFile;

/// The most prompts open at once; past them, the user's own editor.
const MOST: usize = 16;

/// The prompts open.
#[derive(Default)]
pub(super) struct Prompts {
    open: Mutex<Vec<Open>>,
    given: AtomicU64,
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
}

/// `hive edit`'s connection: shows the prompt `path` of `terminal` and holds until the user is
/// done, or the connection ends (it was stopped, or Claude or its terminal ended).
pub(super) async fn edit_prompt<R, W>(
    state: &Arc<State>,
    (terminal, path): (u32, &str),
    mut reader: FramedRead<R, FrameCodec>,
    mut writer: FramedWrite<W, FrameCodec>,
) where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let opened = tokio::task::block_in_place(|| state.open_prompt(terminal, path));
    let Some((prompt, done)) = opened else {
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
    /// drives the terminal, the file is not a prompt or is open already, or too many are.
    fn open_prompt(&self, terminal: u32, path: &str) -> Option<(String, oneshot::Receiver<()>)> {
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
            if open.len() >= MOST || open.iter().any(|prompt| prompt.file.is(&file)) {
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
        if let Some(refused) = self.save_prompt(prompt, Some(content)) {
            self.reply(session, 0, &refused);
        }
    }

    /// Answers `close_prompt`: Claude gets `content`, or, the changes given up, the text it came
    /// with. One not saved stays open.
    pub(super) fn close_prompt(&self, session: &Session, prompt: String, content: Option<String>) {
        if let Some(refused) = self.save_prompt(prompt.clone(), content) {
            return self.reply(session, 0, &refused);
        }
        if let Some(open) = self.prompts.take(&prompt) {
            // `hive edit` may have gone this very moment: the text is in the file all the same.
            let _ = open.done.send(());
        }
        self.tell_prompt(&Control::PromptClosed { prompt });
    }

    /// Saves the prompt; what to answer when it was not.
    fn save_prompt(&self, prompt: String, content: Option<String>) -> Option<Control> {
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

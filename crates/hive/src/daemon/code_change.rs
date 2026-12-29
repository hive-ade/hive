//! The one change of today's settings (38.21e, [`crate::code::change`]): made once the plugins
//! were first read, since it is about their servers too, off the frame loop, and recorded in
//! `plugins.json`. A failure is logged and changes nothing: what was allowed before stands as it
//! did, and the next start tries again. A remote service has no `plugins.json`: its projects keep
//! the answer from before.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use super::State;
use crate::code::{change, discover};
use crate::plugins::{is_id, store};

/// How long what asks for a server waits for the change: no longer for a project's folder that
/// does not answer.
const WAIT: Duration = Duration::from_secs(10);

/// Where the change is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Change {
    /// The plugins were not read yet, or never are (a remote service).
    #[default]
    NotYet,
    Trying,
    /// It failed: the settings mean what they did.
    Failed,
    /// Made, now or by an earlier start.
    Made,
}

impl State {
    /// The plugins were read, and `plugins.json` says whether the change was `made`; whether it is
    /// to be made now ([`State::change_code`]), the first time alone.
    pub(super) fn code_change_due(&self, made: bool) -> bool {
        let first = self.code_change.send_if_modified(|now| {
            let first = *now == Change::NotYet;
            if first {
                *now = if made { Change::Made } else { Change::Trying };
            }
            first
        });
        first && !made
    }

    /// Whether the projects' one answer from before says nothing more.
    pub(super) fn code_changed(&self) -> bool {
        *self.code_change.borrow() == Change::Made
    }

    /// Waits for the change under way, if one is, [`WAIT`] at most: a question it answers is not
    /// asked meanwhile. Once that ran out nothing waits again.
    pub(super) async fn code_change_tried(&self) {
        self.code_change_within(WAIT).await;
    }

    /// [`State::code_change_tried`], for at most `most`.
    async fn code_change_within(&self, most: Duration) {
        let mut now = self.code_change.subscribe();
        let tried = now.wait_for(|now| *now != Change::Trying);
        if tokio::time::timeout(most, tried).await.is_err() {
            self.code_change.send_replace(Change::Failed);
        }
    }

    /// Makes the change: every app gets the settings when they changed, and the servers follow
    /// before anything that waited goes on.
    pub(super) async fn change_code(self: Arc<Self>) {
        let settings = self.code_view();
        // The login shell is asked only for what needs it.
        let path = match change::is_due(&settings) {
            true => discover::search_path(Some(self.users_path().await)),
            false => Default::default(),
        };
        let state = self.clone();
        let done = tokio::task::spawn_blocking(move || state.changed_code(&settings, &path)).await;
        match done.unwrap_or(Err("it did not end".to_owned())) {
            Ok(changes) => {
                if changes {
                    let settings = self.settings.message(self.settings.get().0);
                    self.to_app(0, &settings).await;
                }
                let view = self.code.read(|| change::changed(self.code_view()));
                let login = crate::login_path::known().unwrap_or_default();
                tokio::task::block_in_place(|| self.code.settings_changed(&view, login));
                self.code_change.send_replace(Change::Made);
            }
            Err(why) => {
                eprintln!(
                    "hive: warning: the projects' answers for language servers stay as they were until Hive starts again: {why}"
                );
                self.code_change.send_replace(Change::Failed);
            }
        }
    }

    /// Writes the change of `settings` and records it, the servers looked for on `path`; whether
    /// the settings changed.
    fn changed_code(
        &self,
        settings: &hive_protocol::Settings,
        path: &OsStr,
    ) -> Result<bool, String> {
        let Some((_, file, _)) = self.plugin_places() else {
            return Err(std::io::ErrorKind::Unsupported.to_string());
        };
        let failed = |err: std::io::Error| format!("{}: {err}", file.display());
        // With its plugins ignored, their servers are not known: nothing is changed.
        store::usable(&file).map_err(failed)?;
        let languages = self.code.languages();
        let list = self.projects.list();
        let folders = |id: &str| match list.iter().find(|project| project.id == id) {
            Some(project) => super::code::places(project).collect(),
            // No longer followed.
            None => vec![PathBuf::from(id)],
        };
        let may = |program: &Path| !self.code.in_projects(program);
        let answers = change::answers(settings, &languages, path, &folders, &may);
        // A language turned off that no plugin serves is not offered later.
        let off = settings.code.off.iter();
        let answered: Vec<String> = off
            .filter(|id| is_id(id) && !languages.iter().any(|l| l.language.id == **id))
            .cloned()
            .collect();
        // Looked for before: a folder that does not answer never holds the plugins' changes.
        let _changing = self.plugin_changes.blocking_lock();
        let record = || store::changed(&file, &answered).map_err(failed);
        self.settings.change_code(answers, &record)
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests;

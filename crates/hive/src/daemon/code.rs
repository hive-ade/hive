//! Code intelligence's requests (30.2a, `hive::code`): a file opened, edited and closed in the
//! editor, a server restarted, a project allowed, a server's log and the servers Settings
//! lists. The owner's alone ([`super::roles`]); every app hears of each server's status.

use std::io;
use std::sync::Arc;

use hive_protocol::{Control, Settings};

use super::State;
use super::session::Session;
use crate::code::discover;
use crate::file::{self, Side};
use crate::projects::Projects;

/// Drives the language servers and sends their statuses to every app, until the servers are
/// shut down (the service ends).
pub(super) async fn drive(state: Arc<State>) {
    let taken = state
        .code_driver
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    if let Some((driver, mut statuses)) = taken {
        let manager = state.code.clone();
        let running = manager.run(driver);
        tokio::pin!(running);
        loop {
            tokio::select! {
                Some(status) = statuses.recv() => state.to_app(0, &status).await,
                () = &mut running => return,
            }
        }
    }
}

/// The project of the followed worktree `worktree`, and the text of its file `path` (checked
/// as `open_file` checks it) a server may see: UTF-8 with no NUL, within the viewer's limit;
/// `None` otherwise. A file not there yet is empty.
fn opened(projects: &Projects, worktree: &str, path: &str) -> io::Result<(String, Option<String>)> {
    let dir = projects.worktree(worktree)?;
    let list = projects.list();
    let place = crate::projects::place(&list, worktree).map(|(project, _)| project);
    let project = place.unwrap_or_else(|| worktree.to_owned());
    let side = match file::open_inside(&dir, path)? {
        Some(mut file) => file::limited(&mut file)?,
        None => Side::Bytes(Vec::new()),
    };
    let text = match side {
        Side::Bytes(bytes) if !bytes.contains(&0) => String::from_utf8(bytes).ok(),
        _ => None,
    };
    Ok((project, text))
}

impl State {
    /// `code_open`: answered with the file's server's status, off the frame loop (a server is
    /// found, which may run its `--version`).
    pub(super) fn code_open(
        self: &Arc<Self>,
        session: &Arc<Session>,
        (worktree, path): (String, String),
        token: u64,
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let login = state.users_path().await;
            let reply =
                tokio::task::block_in_place(|| match opened(&state.projects, &worktree, &path) {
                    Ok((project, text)) => {
                        let (settings, _) = state.settings.get();
                        let place = (worktree.as_str(), project.as_str(), path.as_str());
                        state.code.open_as(token, place, text, &settings, login)
                    }
                    Err(err) => Control::Error {
                        message: err.to_string(),
                    },
                });
            state.reply(&session, 0, &reply);
        });
    }

    /// `restart_code_server`, off the frame loop.
    pub(super) fn code_restart(
        self: &Arc<Self>,
        session: &Arc<Session>,
        worktree: String,
        language: String,
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let restarted =
                tokio::task::block_in_place(|| state.code.restart(&worktree, &language));
            if let Some(reply) = restarted {
                state.reply(&session, 0, &reply);
            }
        });
    }

    /// `trust_project`: the answer kept in the settings, which every app gets; the project's
    /// servers start or stop.
    pub(super) async fn trust_project(
        self: &Arc<Self>,
        session: &Session,
        project: String,
        allowed: bool,
    ) {
        let saved = tokio::task::block_in_place(|| {
            self.projects
                .followed(&project)
                .map_err(|err| err.to_string())?;
            self.settings.trust(&project, allowed)
        });
        let reply = match saved {
            Ok(settings) => crate::settings::message(settings),
            Err(message) => Control::SettingsFailed { message },
        };
        self.changed(session, &reply).await;
        if let Control::Settings { settings, .. } = &reply {
            self.code_settings(settings);
        }
    }

    /// The settings changed: the servers follow (`hive::code::Manager::settings_changed`).
    pub(super) fn code_settings(&self, settings: &Settings) {
        let login = crate::login_path::known().unwrap_or_default();
        tokio::task::block_in_place(|| self.code.settings_changed(settings, login));
    }

    /// `list_code_servers`, off the frame loop (each server found runs its `--version`).
    pub(super) fn list_code_servers(self: &Arc<Self>, session: &Arc<Session>) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let login = state.users_path().await;
            let (settings, _) = state.settings.get();
            let path = discover::search_path(Some(login));
            let servers = tokio::task::block_in_place(|| discover::list(&settings.code, &path));
            state.reply(&session, 0, &Control::CodeServers { servers });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "multi_thread")]
    async fn the_servers_are_driven_once_until_they_are_shut_down() {
        let dir = tempfile::tempdir().unwrap();
        let state = super::super::test_state(dir.path());
        let taken = state.code_driver.lock().unwrap().take();
        // Taken already: nothing to drive.
        drive(state.clone()).await;
        *state.code_driver.lock().unwrap() = taken;
        let driving = tokio::spawn(drive(state.clone()));
        tokio::task::yield_now().await;
        state.code.shutdown().await;
        let ended = tokio::time::timeout(std::time::Duration::from_secs(10), driving).await;
        assert!(ended.is_ok_and(|done| done.is_ok()));
        assert!(state.code_driver.lock().unwrap().is_none());
    }
}

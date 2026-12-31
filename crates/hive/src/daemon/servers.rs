//! The requests about the language servers Hive downloads (38.21a, [`crate::servers`]): the
//! list, and a user's click on Install, Cancel or Remove. Each change of one is sent to every
//! app as it comes ([`drive`]).

use std::sync::Arc;

use hive_protocol::Control;

use super::State;
use super::session::Session;
use crate::code::{NoCopy, Stored};
use crate::servers::store::Missing;

/// Why a remote service downloads none.
const REMOTE: &str = "Hive downloads no language server on a remote host";

fn failed(message: impl Into<String>) -> Control {
    Control::PluginFailed {
        message: message.into(),
    }
}

impl State {
    /// Whether this service has a store: a remote one has none, as it has no plugins.
    fn has_store(&self) -> Result<(), String> {
        let local = self.plugins_dir.is_some();
        local.then_some(()).ok_or_else(|| REMOTE.to_owned())
    }

    /// The answer to `list_stored_servers`.
    pub(super) fn stored_servers(&self) -> Control {
        match self.has_store() {
            Ok(()) => Control::StoredServers {
                servers: tokio::task::block_in_place(|| self.server_store.all()),
            },
            Err(why) => failed(why),
        }
    }

    /// Hive's own copy of `plugin`'s server, to start it (38.21c): the one the app carries is
    /// installed first when it is due. Blocks on that.
    pub(super) fn server_copy(&self, plugin: &str) -> Result<Stored, NoCopy> {
        self.has_store().map_err(|_| NoCopy::NotInstalled)?;
        let lease = self.server_store.need(plugin).map_err(|why| match why {
            Missing::NotInstalled => NoCopy::NotInstalled,
            Missing::Damaged => NoCopy::Damaged,
            Missing::Refused(why) => NoCopy::Refused(why),
        })?;
        Ok(Stored {
            name: lease.name().to_owned(),
            program: lease.program().to_owned(),
            folder: lease.folder().to_owned(),
            held: Box::new(lease),
        })
    }

    /// Whether [`State::server_copy`] of `plugin` installs it first, from what the app carries.
    /// Blocks on the disk.
    pub(super) fn server_carried(&self, plugin: &str) -> bool {
        self.has_store().is_ok() && self.server_store.carries(plugin)
    }

    /// Starts the install the user of `session` clicked; told by `stored_server` to every app.
    pub(super) fn install_server(&self, session: &Session, plugin: &str) {
        let started = self
            .has_store()
            .and_then(|()| tokio::task::block_in_place(|| self.server_store.install(plugin)));
        if let Err(why) = started {
            self.reply(session, 0, &failed(why));
        }
    }

    /// Removes a server for the user of `session`: begun here, in the order asked, and ended off
    /// the frame loop, as an install on its way ends first. The servers that run from it stop.
    pub(super) fn remove_server(self: &Arc<Self>, session: &Arc<Session>, plugin: &str) {
        let removal = self.has_store().map(|()| self.server_store.remove(plugin));
        let (state, to) = (self.clone(), session.clone());
        session.spawn(async move {
            let removed = match removal {
                Ok(removal) => removal.await,
                Err(why) => Err(why),
            };
            // The servers that run from it stop once it is told ([`drive`]).
            if let Err(why) = removed {
                state.reply(&to, 0, &failed(why));
            }
        });
    }
}

/// Sends each change of a server to every app, until the service ends.
pub(super) async fn drive(state: Arc<State>) {
    let taken = state.servers_changed.lock().await.take();
    let Some(mut changed) = taken else {
        return;
    };
    while let Some(change) = changed.recv().await {
        let told = Control::StoredServer {
            server: change.server.clone(),
        };
        state.to_app(0, &told).await;
        // The open files' line and servers follow (38.21d). What is looked for is not waited
        // for: it may itself wait for an install, told here.
        let _ = state.code.store_changed(change.clone());
        state.listed_server(change.server).await;
    }
}

#[cfg(test)]
mod tests;

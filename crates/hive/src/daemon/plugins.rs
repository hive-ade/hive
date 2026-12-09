//! The plugins' code in the service (31.2f): their processes ([`crate::plugins::host`],
//! `State::plugin_hosts`, which a call of a plugin goes through) and a plugin turned off after
//! its crashes.

use std::sync::Arc;

use hive_protocol::Control;
use tokio::sync::mpsc;

use super::State;
use crate::plugins::host::TurnedOff;

/// Tells the apps of each plugin turned off, until the service ends.
pub(super) async fn drive(state: Arc<State>) {
    let taken = state
        .plugins_off
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    // Taken already: nothing to tell, at once.
    let mut turned_off = taken.unwrap_or_else(|| mpsc::unbounded_channel().1);
    while let Some(off) = turned_off.recv().await {
        state.plugin_turned_off(off).await;
    }
}

impl State {
    /// `off` turned a plugin off: its entry in `plugins` says why (its commands leave the keymap),
    /// and each app shows it once.
    async fn plugin_turned_off(&self, off: TurnedOff) {
        let mut sent = self.plugins.lock().await;
        let mut catalog = sent.catalog().clone();
        catalog.set_stopped(&self.plugin_hosts.turned_off());
        let name = (catalog.plugins().iter())
            .find(|plugin| plugin.info.id == off.id)
            .map_or(off.id.clone(), |plugin| plugin.info.name.clone());
        self.send_plugins_catalog(&mut sent, catalog).await;
        let message = format!("{name} was turned off: {}", off.why);
        self.to_app(0, &Control::Notice { message }).await;
    }
}

#[cfg(test)]
mod tests;

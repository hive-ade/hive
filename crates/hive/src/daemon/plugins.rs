//! The plugins' requests (31.2i, `docs/spike/plugins.md` §6, §7): the install dialog, an install
//! confirmed or cancelled, a removal, the switches and grants of Settings → Plugins, the check
//! for updates, and `hive plugin dev`. Each change of `plugins.json` is made under
//! [`State::plugin_changes`], then the plugins are read again and every app sent what changed.
//! A dev plugin's folder is watched, so its edits are read again too.
//!
//! The plugins' code (31.2f): their processes ([`crate::plugins::host`],
//! `State::plugin_hosts`, which a call of a plugin goes through) and a plugin turned off after
//! its crashes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hive_protocol::Control;
use hive_protocol::plugin::{PluginFrom, PluginPermission, PluginSource};
use tokio::sync::mpsc;

use super::State;
use super::session::Session;
use crate::plugins::host::TurnedOff;
use crate::plugins::install::{self, Before};

/// The system's git, with nothing added to its environment.
const SYSTEM: install::System<'static> = install::System { env: &[] };

/// Why a remote service does nothing for plugins.
const REMOTE: &str = "Plugins are this Mac's: a remote host has none";

/// A failure, as the app or the CLI shows it.
fn failed(message: impl Into<String>) -> Control {
    Control::PluginFailed {
        message: message.into(),
    }
}

/// Where a review's plugin comes from: the app's dialog, or `hive plugin dev`.
pub(super) enum Asked {
    Install(PluginFrom),
    Dev(String),
}

/// A plugin request of the app that fetches: the install dialog, the check for updates.
pub(super) enum Fetch {
    Install(PluginFrom),
    Updates,
}

/// A plugin request of the app that changes `plugins.json`.
pub(super) enum Change {
    Confirm(u64),
    Cancel(u64),
    Remove(String),
    Enable(String, bool),
    Grant(String, PluginPermission, bool),
}

impl State {
    /// `~/.hive/plugins`, `plugins.json` and `~/.hive/plugins-data`; `None` on a remote service.
    fn plugin_places(&self) -> Option<(PathBuf, PathBuf, PathBuf)> {
        let dir = self.plugins_dir.clone()?;
        let file = dir.with_extension("json");
        let data = dir.with_file_name("plugins-data");
        Some((dir, file, data))
    }

    /// Answers a fetch of `session` off the frame loop: a clone or an `ls-remote` takes long.
    pub(super) fn plugin_fetch(self: &Arc<Self>, session: &Arc<Session>, fetch: Fetch) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let reply = state.plugin_fetched(fetch).await;
            state.reply(&session, 0, &reply);
        });
    }

    /// The answer to a fetch: the install dialog, or the newer tags.
    async fn plugin_fetched(&self, fetch: Fetch) -> Control {
        let Some((dir, file, _)) = self.plugin_places() else {
            return failed(REMOTE);
        };
        match fetch {
            Fetch::Install(from) => self.plugin_review(&dir, &file, Asked::Install(from)).await,
            Fetch::Updates => {
                let versions = self.plugin_versions().await;
                let version = |id: &str| versions.get(id).cloned();
                let (updates, problems) = tokio::task::block_in_place(|| {
                    install::updates(&dir, &file, &version, &SYSTEM)
                });
                Control::PluginUpdates { updates, problems }
            }
        }
    }

    /// Makes a change of `session` in the frame loop, so changes are made in the order asked (a
    /// switch flipped twice ends as the user left it). One made is answered by the `plugins`
    /// every app is then sent; one refused by `plugin_failed`.
    pub(super) async fn plugin_change(self: &Arc<Self>, session: &Arc<Session>, change: Change) {
        if let Some(reply) = self.plugin_changed(change).await {
            self.reply(session, 0, &reply);
        }
    }

    /// [`State::plugin_change`]'s answer, if any.
    async fn plugin_changed(self: &Arc<Self>, change: Change) -> Option<Control> {
        let Some((dir, file, data)) = self.plugin_places() else {
            return Some(failed(REMOTE));
        };
        let done = match change {
            Change::Cancel(review) => {
                let mut changes = self.plugin_changes.lock().await;
                tokio::task::block_in_place(|| changes.cancel(review));
                return None;
            }
            Change::Confirm(review) => {
                let mut changes = self.plugin_changes.lock().await;
                match changes.take(review) {
                    Some(pending) => {
                        tokio::task::block_in_place(|| install::confirm(&dir, &file, &pending))
                    }
                    None => Err("This install is no longer waiting: start it again".to_owned()),
                }
            }
            Change::Remove(id) => {
                let _changing = self.plugin_changes.lock().await;
                tokio::task::block_in_place(|| install::remove(&dir, &file, &data, &id))
            }
            Change::Enable(id, enabled) => {
                let _changing = self.plugin_changes.lock().await;
                let done = tokio::task::block_in_place(|| install::enable(&file, &id, enabled));
                // Turned on again, one turned off for its crashes may run again (31.2f).
                if enabled && done.is_ok() {
                    self.plugin_hosts.reset(&id);
                }
                done
            }
            Change::Grant(id, permission, granted) => {
                let asked = self.plugin_info(&id).await.map(|info| info.permissions);
                let _changing = self.plugin_changes.lock().await;
                match asked {
                    Some(asked) => tokio::task::block_in_place(|| {
                        install::grant(&file, &id, &asked, permission, granted)
                    }),
                    None => Err(format!("No plugin {}", crate::plugins::clip(&id))),
                }
            }
        };
        match done {
            Ok(()) => {
                self.reload_plugins().await;
                None
            }
            Err(message) => Some(failed(message)),
        }
    }

    /// The install dialog of `asked`'s plugin, kept to confirm when it can be installed.
    async fn plugin_review(&self, dir: &Path, file: &Path, asked: Asked) -> Control {
        let befores = self.plugin_befores().await;
        let before = |id: &str| befores.get(id).cloned();
        // Its code checked by `hive-plugins` beside this program (31.2f), as it will run it.
        let checker = crate::plugins::host::program().unwrap_or_default();
        let number = install::number();
        let made = tokio::task::block_in_place(|| match &asked {
            Asked::Install(from) => {
                install::review(dir, file, from, &before, (number, &checker), &SYSTEM)
            }
            Asked::Dev(folder) => {
                install::review_dev(dir, file, folder, &before, (number, &checker))
            }
        });
        match made {
            Ok((review, pending)) => {
                if let Some(pending) = pending {
                    let mut changes = self.plugin_changes.lock().await;
                    tokio::task::block_in_place(|| changes.keep(number, pending));
                }
                Control::PluginReview { review }
            }
            Err(message) => failed(message),
        }
    }

    /// `hive plugin dev <folder>`: its review, also sent to every app when it can be installed
    /// (the user confirms it there).
    pub(super) async fn plugin_dev(&self, folder: String) -> Control {
        let Some((dir, file, _)) = self.plugin_places() else {
            return failed(REMOTE);
        };
        let review = self.plugin_review(&dir, &file, Asked::Dev(folder)).await;
        if let Control::PluginReview { review: shown } = &review
            && shown.problems.is_empty()
        {
            self.to_app(0, &review).await;
        }
        review
    }

    /// `get_plugin_log`: the last of plugin `id`'s log (31.2f), each control or invisible
    /// character but a line's end and a tab shown as a space: it is the plugin's own output.
    pub(super) fn plugin_log(&self, id: String) -> Control {
        let log = self.plugin_hosts.log(&id);
        let text = String::from_utf8_lossy(&log).chars().map(shown).collect();
        Control::PluginLog { id, text }
    }

    /// The plugin `id` as last read.
    async fn plugin_info(&self, id: &str) -> Option<hive_protocol::plugin::PluginInfo> {
        let sent = self.plugins.lock().await;
        let plugins = sent.catalog().plugins();
        let found = plugins.iter().find(|plugin| plugin.info.id == id);
        found.map(|plugin| plugin.info.clone())
    }

    /// Each plugin's version as last read.
    async fn plugin_versions(&self) -> BTreeMap<String, String> {
        let sent = self.plugins.lock().await;
        let plugins = sent.catalog().plugins().iter();
        plugins
            .map(|plugin| (plugin.info.id.clone(), plugin.info.version.clone()))
            .collect()
    }

    /// What each plugin was, for an update's dialog: what its manifest asked, or, for a dev
    /// plugin (whose folder is already the new one), what it was granted.
    async fn plugin_befores(&self) -> BTreeMap<String, Before> {
        let sent = self.plugins.lock().await;
        let plugins = sent.catalog().plugins().iter();
        plugins
            .map(|plugin| {
                let info = &plugin.info;
                let dev = matches!(info.source, Some(PluginSource::Dev { .. }));
                let asked = if dev {
                    &info.granted
                } else {
                    &info.permissions
                };
                let before = Before {
                    version: info.version.clone(),
                    asked: asked.clone(),
                };
                (info.id.clone(), before)
            })
            .collect()
    }

    /// Watches the dev plugins' `folders` (those not watched yet), and stops watching those no
    /// longer there: a change pokes [`State::plugins_poke`].
    pub(super) async fn watch_dev_plugins(self: &Arc<Self>, folders: Vec<PathBuf>) {
        let mut watches = self.plugin_watches.lock().await;
        watches.retain(|folder, task| {
            let kept = folders.contains(folder);
            if !kept {
                task.abort();
            }
            kept
        });
        for folder in folders {
            if watches.contains_key(&folder) {
                continue;
            }
            let state = Arc::downgrade(self);
            let task = tokio::spawn(watch_dev(state, folder.clone()));
            watches.insert(folder, task);
        }
    }
}

/// `c` of a plugin's log as the app shows it.
fn shown(c: char) -> char {
    match c {
        '\n' | '\t' => c,
        c if crate::adapter::invisible(c) => ' ',
        c => c,
    }
}

/// Pokes the plugins' reload each time the dev plugin's `folder` changes, while the service
/// lives; a folder that can't be watched is only read again when asked. The watch is made off
/// the runtime's threads: it walks the folder. Once it is in place the folder is read again
/// once: the read that found it came first, so an edit made before the watch had no event.
async fn watch_dev(state: std::sync::Weak<State>, folder: PathBuf) {
    let at = folder.clone();
    let made = tokio::task::spawn_blocking(move || crate::theme::folder::Watch::recursive(&at));
    let watch = made.await.map_err(std::io::Error::other);
    let mut watch = match watch.and_then(std::convert::identity) {
        Ok(watch) => watch,
        Err(err) => {
            let shown = folder.display();
            return eprintln!("hive: warning: cannot watch the dev plugin {shown}: {err}");
        }
    };
    loop {
        let Some(live) = state.upgrade() else { return };
        live.plugins_poke.notify_one();
        drop(live);
        watch.changed().await;
    }
}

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

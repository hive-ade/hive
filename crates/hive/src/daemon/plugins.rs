//! The plugins' requests (31.2i, `docs/spike/plugins.md` §6, §7): the install dialog, an install
//! confirmed or cancelled, a removal, the switches and grants of Settings → Plugins, the check
//! for updates, and `hive plugin dev`. Each change of `plugins.json` is made under
//! [`State::plugin_changes`], then the plugins are read again and every app sent what changed.
//! A dev plugin's folder is watched, so its edits are read again too.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hive_protocol::Control;
use hive_protocol::plugin::{PluginFrom, PluginPermission, PluginSource};

use super::State;
use super::session::Session;
use crate::plugins::install::{self, Before};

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

/// A plugin request of the app (`plugin_install` … `plugin_check_updates`).
pub(super) enum Request {
    Install(PluginFrom),
    Confirm(u64),
    Cancel(u64),
    Remove(String),
    Enable(String, bool),
    Grant(String, PluginPermission, bool),
    CheckUpdates,
}

impl State {
    /// `~/.hive/plugins`, `plugins.json` and `~/.hive/plugins-data`; `None` on a remote service.
    fn plugin_places(&self) -> Option<(PathBuf, PathBuf, PathBuf)> {
        let dir = self.plugins_dir.clone()?;
        let file = dir.with_extension("json");
        let data = dir.with_file_name("plugins-data");
        Some((dir, file, data))
    }

    /// Answers a plugin request of `session`: a fetch or a check for updates off the frame loop
    /// (a clone or an `ls-remote` takes long), every change of `plugins.json` in it, so they
    /// are made in the order asked (a switch flipped twice ends as the user left it).
    pub(super) async fn plugin_request(self: &Arc<Self>, session: &Arc<Session>, request: Request) {
        if let Request::Install(_) | Request::CheckUpdates = request {
            let (state, session, work) = (self.clone(), session.clone(), session.clone());
            work.spawn(async move {
                if let Some(reply) = state.plugin_answer(request).await {
                    state.reply(&session, 0, &reply);
                }
            });
        } else if let Some(reply) = self.plugin_answer(request).await {
            self.reply(session, 0, &reply);
        }
    }

    /// The answer to a plugin request, if any: a change made is answered by the `plugins` every
    /// app is then sent.
    async fn plugin_answer(self: &Arc<Self>, request: Request) -> Option<Control> {
        let Some((dir, file, data)) = self.plugin_places() else {
            return Some(failed(REMOTE));
        };
        let done = match request {
            Request::Install(from) => {
                return Some(self.plugin_review(&dir, &file, Asked::Install(from)).await);
            }
            Request::CheckUpdates => {
                let versions = self.plugin_versions().await;
                let version = |id: &str| versions.get(id).cloned();
                let (updates, problems) =
                    tokio::task::block_in_place(|| install::updates(&dir, &file, &version, &[]));
                return Some(Control::PluginUpdates { updates, problems });
            }
            Request::Cancel(review) => {
                let mut changes = self.plugin_changes.lock().await;
                tokio::task::block_in_place(|| changes.cancel(review));
                return None;
            }
            Request::Confirm(review) => {
                let mut changes = self.plugin_changes.lock().await;
                match changes.take(review) {
                    Some(pending) => {
                        tokio::task::block_in_place(|| install::confirm(&dir, &file, &pending))
                    }
                    None => Err("This install is no longer waiting: start it again".to_owned()),
                }
            }
            Request::Remove(id) => {
                let _changing = self.plugin_changes.lock().await;
                tokio::task::block_in_place(|| install::remove(&dir, &file, &data, &id))
            }
            Request::Enable(id, enabled) => {
                let _changing = self.plugin_changes.lock().await;
                tokio::task::block_in_place(|| install::enable(&file, &id, enabled))
            }
            Request::Grant(id, permission, granted) => {
                let asked = self.plugin_info(&id).await.map(|info| info.permissions);
                let _changing = self.plugin_changes.lock().await;
                let asked = asked.unwrap_or_default();
                tokio::task::block_in_place(|| {
                    install::grant(&file, &id, &asked, permission, granted)
                })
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
        let number = install::number();
        let made = tokio::task::block_in_place(|| match &asked {
            Asked::Install(from) => install::review(dir, file, from, &before, number, &[]),
            Asked::Dev(folder) => install::review_dev(dir, file, folder, &before, number),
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
            let watch = crate::theme::folder::Watch::recursive(&folder);
            let task = tokio::spawn(watch_dev(state, folder.clone(), watch));
            watches.insert(folder, task);
        }
    }
}

/// Pokes the plugins' reload each time the dev plugin's `folder` changes, while the service
/// lives; a folder that can't be watched is only read again when asked.
async fn watch_dev(
    state: std::sync::Weak<State>,
    folder: PathBuf,
    watch: std::io::Result<crate::theme::folder::Watch>,
) {
    let mut watch = match watch {
        Ok(watch) => watch,
        Err(err) => {
            let shown = folder.display();
            return eprintln!("hive: warning: cannot watch the dev plugin {shown}: {err}");
        }
    };
    loop {
        watch.changed().await;
        let Some(state) = state.upgrade() else { return };
        state.plugins_poke.notify_one();
    }
}

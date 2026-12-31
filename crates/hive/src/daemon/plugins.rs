//! The plugins' requests (31.2i, `docs/spike/plugins.md` §6, §7): the install dialog, an install
//! confirmed or cancelled, a removal, the switches and grants of Settings → Plugins, the check
//! for updates, and `hive plugin dev`. Each change of `plugins.json` is made under
//! [`State::plugin_changes`], then the plugins are read again and every app sent what changed.
//! A dev plugin's folder is watched, so its edits are read again too.
//!
//! The plugins' code (31.2f): their processes ([`crate::plugins::host`],
//! `State::plugin_hosts`, which a call of a plugin goes through) and a plugin turned off after
//! its crashes. What their host calls reach of the service, where a call may be made, and the
//! events (31.2g).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::Duration;

use hive_protocol::Control;
use hive_protocol::plugin::host::{PluginAgent, PluginContext, PluginEvent};
use hive_protocol::plugin::{Permissions, PluginFrom, PluginPermission, PluginSource};
use serde_json::Value as Json;
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::State;
use super::session::Session;
use crate::plugins::calls::{Pending, Service};
use crate::plugins::host::{Code, TurnedOff};
use crate::plugins::install::{self, Before};
use crate::plugins::manifest::{Events, Setting, SettingKind};
use crate::plugins::secrets::{Keychain, SECURITY, Secrets};
use crate::plugins::store::Installed;
use crate::states::Agent;

mod views;

/// How often the plugins' timers are looked at.
const TIMER_TICK: Duration = Duration::from_secs(1);

/// The system's git, with nothing added to its environment.
pub(super) const SYSTEM: install::System<'static> = install::System { env: &[] };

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
    pub(super) fn plugin_places(&self) -> Option<(PathBuf, PathBuf, PathBuf)> {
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
                let told = self.plugin_confirmed(&dir, &file, review).await;
                self.tell_list().await;
                return told;
            }
            Change::Remove(id) => {
                let told = self.plugin_removed([&dir, &file, &data], &id).await;
                self.listing.settled(&id);
                self.tell_list().await;
                return told;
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
            Ok(made) => {
                // Withdrawn from Hive's list, its own Git address does not bring it back (39.12f).
                let list = self.server_store.lists().list();
                let (review, pending) = tokio::task::block_in_place(|| {
                    let (installed, _) = Installed::load(file);
                    install::unless_withdrawn(&list, &installed.listed(), made)
                });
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

    /// Confirms review `review` (its plugin installed, `dir` and `file`), then deletes the
    /// secrets an update no longer declares (R32.5.13): the plugins read again then; why not,
    /// or why a secret is left (still recorded, so a removal tries again).
    async fn plugin_confirmed(
        self: &Arc<Self>,
        dir: &Path,
        file: &Path,
        review: u64,
    ) -> Option<Control> {
        let (id, dropped) = {
            let mut changes = self.plugin_changes.lock().await;
            let Some(pending) = changes.take(review) else {
                return Some(failed("This install is no longer waiting: start it again"));
            };
            match tokio::task::block_in_place(|| install::confirm(dir, file, &pending)) {
                Ok(dropped) => (pending.id, dropped),
                Err(message) => return Some(failed(message)),
            }
        };
        self.listing.settled(&id);
        self.plugin_replaced(file, id, dropped).await
    }

    /// The plugin `id` was installed or updated: deletes its secrets `dropped`, which it no longer
    /// declares, and reads the plugins again.
    pub(super) async fn plugin_replaced(
        self: &Arc<Self>,
        file: &Path,
        id: String,
        dropped: BTreeSet<String>,
    ) -> Option<Control> {
        let left = self.forget_secrets(&id, &dropped);
        let deleted = (dropped.into_iter())
            .filter(|key| !left.contains_key(key))
            .collect();
        let recorded = {
            let _changing = self.plugin_changes.lock().await;
            tokio::task::block_in_place(|| install::forgotten(file, &id, &deleted))
        };
        self.reload_plugins().await;
        let what =
            format!("{id} is updated, but the Keychain still holds secrets it no longer declares");
        let told = recorded.err().or_else(|| still_there(&what, &left));
        told.map(failed)
    }

    /// Removes plugin `id` (its folder, entry and data, from `places`), and its secrets (31.2g):
    /// those its entry recorded (R32.5.13) and those its manifest declares, as last read. The
    /// plugins read again then; why not, or why a secret is left.
    async fn plugin_removed(self: &Arc<Self>, places: [&Path; 3], id: &str) -> Option<Control> {
        let [dir, file, data] = places;
        let mut keys = self.plugin_secret_keys(id).await;
        let (installed, _) = tokio::task::block_in_place(|| Installed::load(file));
        let listed = installed.listed().contains(id);
        let removed = {
            let _changing = self.plugin_changes.lock().await;
            tokio::task::block_in_place(|| install::remove(dir, file, data, id))
        };
        match removed {
            Ok(recorded) => keys.extend(recorded),
            Err(message) => return Some(failed(message)),
        }
        let left = self.forget_secrets(id, &keys);
        self.reload_plugins().await;
        // The server the list gave it goes with it; one of Hive's own languages keeps its own.
        let own = crate::plugins::shipped::ids().iter().any(|own| own == id);
        if listed && !own && tokio::task::block_in_place(|| self.server_store.holds(id)) {
            // One that could not be deleted is still in the servers' list, to remove there.
            tokio::spawn(self.server_store.remove(id));
        }
        let what = format!("{id} is removed, but not its secrets in the Keychain");
        still_there(&what, &left).map(failed)
    }

    /// The keys of the `secret` settings plugin `id` declares, as last read.
    async fn plugin_secret_keys(&self, id: &str) -> BTreeSet<String> {
        let sent = self.plugins.lock().await;
        let manifest = sent.catalog().find(id).and_then(|p| p.manifest.as_ref());
        let settings = manifest.map(|manifest| manifest.settings.iter());
        let secret = |setting: &&Setting| setting.kind == SettingKind::Secret;
        let keys = settings.into_iter().flatten().filter(secret);
        keys.map(|setting| setting.key.clone()).collect()
    }

    /// Deletes plugin `id`'s secrets `keys` from where they are kept: each still there, with
    /// why. Where none are kept, none is there.
    fn forget_secrets(&self, id: &str, keys: &BTreeSet<String>) -> BTreeMap<String, String> {
        let Some(secrets) = self.plugin_hosts.secrets() else {
            return BTreeMap::new();
        };
        let mut left = BTreeMap::new();
        for key in keys {
            if let Err(e) = tokio::task::block_in_place(|| secrets.set(id, key, None)) {
                left.insert(key.clone(), e.to_string());
            }
        }
        left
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
    pub(super) async fn plugin_befores(&self) -> BTreeMap<String, Before> {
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

/// `what` (a plugin removed or updated) with the secrets `left` in the Keychain, each with
/// why; `None` when none is.
fn still_there(what: &str, left: &BTreeMap<String, String>) -> Option<String> {
    let each: Vec<String> = (left.iter())
        .map(|(key, why)| format!("{key} ({why})"))
        .collect();
    (!each.is_empty()).then(|| format!("{what}: {}", each.join(", ")))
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

/// The service as the plugins' host calls reach it: the state, while it lives.
pub(super) struct Host {
    state: Weak<State>,
    secrets: Option<Arc<dyn Secrets>>,
}

impl Service for Host {
    fn worktree(&self, worktree: &str) -> std::io::Result<PathBuf> {
        let state = self.state.upgrade().ok_or(std::io::ErrorKind::NotFound)?;
        state.projects.tree(worktree).map(|(dir, _)| dir)
    }

    fn agents(&self) -> Pending<'_, Vec<PluginAgent>> {
        Box::pin(async move {
            let Some(state) = self.state.upgrade() else {
                return Vec::new();
            };
            let agents = state.agents.lock().await;
            // Not those of a closed terminal held for its Undo (36.20).
            let mut shown: Vec<PluginAgent> = (agents.iter())
                .filter(|(_, agent)| !state.holds.has(agent.channel))
                .map(|(id, agent)| plugin_agent(id, agent))
                .collect();
            shown.sort_by(|a, b| a.id.cmp(&b.id));
            shown
        })
    }

    fn notify(&self, message: String) -> Pending<'_, ()> {
        Box::pin(async move {
            if let Some(state) = self.state.upgrade() {
                state.to_app(0, &Control::Notice { message }).await;
            }
        })
    }

    fn settings(&self, id: &str) -> BTreeMap<String, Json> {
        let state = self.state.upgrade();
        let settings = state.map(|state| state.settings.get().0);
        let mine = settings.and_then(|mut settings| settings.plugins.remove(id));
        mine.map(|mine| mine.settings).unwrap_or_default()
    }

    fn data(&self) -> Option<PathBuf> {
        let dir = self.state.upgrade()?.plugins_dir.clone()?;
        Some(dir.with_file_name("plugins-data"))
    }

    fn secrets(&self) -> Option<Arc<dyn Secrets>> {
        self.secrets.clone()
    }

    fn path(&self) -> Option<OsString> {
        crate::login_path::known().or_else(|| std::env::var_os("PATH"))
    }

    fn code(&self, id: &str, event: &PluginEvent) -> Pending<'_, Option<(Code, u64)>> {
        let (id, event) = (id.to_owned(), event.clone());
        Box::pin(async move { self.state.upgrade()?.plugin_code(&id, &event).await })
    }

    fn refresh(&self, id: &str, view: &str) -> Pending<'_, bool> {
        let (id, view) = (id.to_owned(), view.to_owned());
        Box::pin(async move {
            let Some(state) = self.state.upgrade() else {
                return false;
            };
            state.plugin_refresh(&id, &view).await
        })
    }
}

/// `agent` (session `id`) as a plugin sees it: its state, title and activity only (Q12).
pub(super) fn plugin_agent(id: &str, agent: &Agent) -> PluginAgent {
    let listed = agent.listed(id);
    let state = serde_json::to_value(listed.state).ok();
    PluginAgent {
        id: id.to_owned(),
        state: (state.as_ref().and_then(Json::as_str))
            .unwrap_or_default()
            .to_owned(),
        title: listed.title.unwrap_or_default(),
        activity: listed.activity.unwrap_or_default(),
    }
}

/// Whether `events` (a manifest's) holds `event`, and `granted` the permission it needs.
fn subscribed(events: &Events, granted: &Permissions, event: &PluginEvent) -> bool {
    match event {
        PluginEvent::WorktreeShown => events.worktree_shown,
        PluginEvent::FileSaved { .. } => events.file_saved && granted.files,
        PluginEvent::AgentState { .. } => events.agent_state && granted.agents,
        PluginEvent::Timer => events.timer.is_some(),
    }
}

/// Calls each plugin in use whose `timer` came round, every [`TIMER_TICK`], until the service
/// ends; a plugin's first comes one period after it is first seen in use, never at start.
pub(super) async fn timers(state: Arc<State>) {
    let mut every = tokio::time::interval(TIMER_TICK);
    let mut last: HashMap<String, Instant> = HashMap::new();
    loop {
        every.tick().await;
        state.timer_tick(&mut last, Instant::now()).await;
    }
}

impl State {
    /// The plugins' host calls reach this state from now on (31.2g), the Keychain where there
    /// is one.
    pub(super) fn serve_plugins(self: &Arc<Self>) {
        let host = self.plugin_service(SECURITY.as_ref());
        self.plugin_hosts.serve(Arc::new(host));
    }

    /// What the host calls reach: this state, and the Keychain through `security` when it is
    /// there (macOS's only: Windows is frozen, D17.0, and gets none).
    pub(super) fn plugin_service(self: &Arc<Self>, security: &std::path::Path) -> Host {
        let found = Keychain::found(security.to_path_buf());
        Host {
            state: Arc::downgrade(self),
            secrets: found.map(|k| Arc::new(k) as Arc<dyn Secrets>),
        }
    }

    /// Whether `context` is where this service may say a plugin's call is made (31.2g): here,
    /// in a worktree it follows (or none); or in a remote space it knows of, by its host alias,
    /// its worktree a path no longer than one may be. Why not, said to the user.
    pub(super) fn plugin_place(&self, context: &PluginContext, what: &str) -> Result<(), String> {
        let worktree = context.worktree.as_deref();
        let Some(host) = context.host.as_deref() else {
            let followed = worktree
                .is_none_or(|w| tokio::task::block_in_place(|| self.projects.tree(w)).is_ok());
            return match followed {
                true => Ok(()),
                false => Err(format!("Where {what} is not a worktree Hive follows")),
            };
        };
        let remote = self.settings.get().0.remote;
        let known = remote.hosts.iter().any(|alias| alias == host)
            || remote.joined.iter().any(|joined| joined.alias == host);
        let short = worktree.is_none_or(|w| w.len() <= crate::dirs::PATH_LIMIT);
        match known && short {
            true => Ok(()),
            false => Err(format!("Where {what} is not a space Hive knows")),
        }
    }

    /// `event` at `context` for every plugin in use that subscribed to it and was granted
    /// what it needs (spike §5.6), each in the background.
    pub(super) async fn plugin_event(&self, event: PluginEvent, context: PluginContext) {
        let sent = self.plugins.lock().await;
        for plugin in sent.catalog().enabled() {
            let wanted = (plugin.manifest.as_ref())
                .is_some_and(|m| subscribed(&m.events, plugin.granted(), &event));
            if wanted {
                let (event, context) = (event.clone(), context.clone());
                self.plugin_hosts.event(&plugin.info.id, event, context);
            }
        }
    }

    /// Plugin `id`'s code now, when it is in use, asked for `event` and was granted what it
    /// needs; none otherwise (an event waiting for it is then dropped).
    async fn plugin_code(&self, id: &str, event: &PluginEvent) -> Option<(Code, u64)> {
        let sent = self.plugins.lock().await;
        // Read with the catalog: each change of it ends the processes it changed under this
        // lock (`plugins_changed`), counted there (`Hosts::retain`).
        let changes = self.plugin_hosts.changes();
        let plugin = sent.catalog().find(id)?;
        let manifest = plugin.enabled()?;
        let wanted = subscribed(&manifest.events, plugin.granted(), event);
        let code = plugin.code().filter(|_| wanted)?;
        Some((code, changes))
    }

    /// The worktree shown is now `worktree` (an app's `view`, the `owner`'s or not):
    /// `worktree-shown` when the owner's changed to one this service follows. A teammate's view
    /// is not where the user is.
    pub(super) async fn plugin_shown(&self, owner: bool, worktree: Option<String>) {
        // Nor does it change what the owner's shows.
        if !owner {
            return;
        }
        let followed =
            worktree.filter(|w| tokio::task::block_in_place(|| self.projects.tree(w)).is_ok());
        let changed = {
            let mut shown =
                (self.plugin_shown.lock()).unwrap_or_else(std::sync::PoisonError::into_inner);
            let changed = *shown != followed;
            shown.clone_from(&followed);
            changed
        };
        if let Some(worktree) = followed.filter(|_| changed) {
            let context = PluginContext {
                host: None,
                worktree: Some(worktree),
            };
            self.plugin_event(PluginEvent::WorktreeShown, context).await;
        }
    }

    /// The file `path` of the followed worktree `worktree` was saved: `file-saved`.
    pub(super) async fn plugin_saved(&self, worktree: String, path: String) {
        let context = PluginContext {
            host: None,
            worktree: Some(worktree),
        };
        self.plugin_event(PluginEvent::FileSaved { path }, context)
            .await;
    }

    /// Agent `id` is now `agent`, `before` as plugins saw it: `agent-state` when its state, title
    /// or activity changed.
    pub(super) fn plugin_agent_changed(
        self: &Arc<Self>,
        id: &str,
        agent: &Agent,
        before: Option<PluginAgent>,
    ) {
        let now = plugin_agent(id, agent);
        if before.as_ref() == Some(&now) || self.holds.has(agent.channel) {
            return;
        }
        let context = PluginContext {
            host: None,
            worktree: agent.worktree.clone(),
        };
        let state = self.clone();
        let event = PluginEvent::AgentState { agent: now };
        tokio::spawn(async move { state.plugin_event(event, context).await });
    }

    /// The plugins in use whose `timer` came round at `now` since `last` (by plugin) are
    /// called, with the worktree shown.
    async fn timer_tick(&self, last: &mut HashMap<String, Instant>, now: Instant) {
        let due: Vec<_> = {
            let sent = self.plugins.lock().await;
            let mut due = Vec::new();
            for plugin in sent.catalog().enabled() {
                let timer = plugin.manifest.as_ref().and_then(|m| m.events.timer);
                let Some(secs) = timer else {
                    continue;
                };
                let id = &plugin.info.id;
                let since = *last.entry(id.clone()).or_insert(now);
                if now.duration_since(since) >= Duration::from_secs(secs) {
                    last.insert(id.clone(), now);
                    due.push(id.clone());
                }
            }
            due
        };
        let worktree = (self.plugin_shown.lock())
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        for id in due {
            let context = PluginContext {
                host: None,
                worktree: worktree.clone(),
            };
            self.plugin_hosts.event(&id, PluginEvent::Timer, context);
        }
    }
}

impl State {
    /// `off` turned a plugin off: as any change of the plugins, its entry in `plugins` says why
    /// (its commands leave the keymap), its themes, grammars and servers leave the lists
    /// (31.2m), its views say so (31.2h); and each app shows it once, after all that, or at
    /// most [`super::PLUGINS_WAIT`] later while a read of the plugins holds it back (a dev
    /// plugin's folder on a mount that no longer answers): the rest follows when it is done.
    async fn plugin_turned_off(self: &Arc<Self>, off: TurnedOff) {
        let state = self.clone();
        let change = tokio::spawn(async move {
            // In turn with the reads of the plugins: the catalog as last read, with this one off.
            let _reloading = state.plugins_reload.lock().await;
            let catalog = state.plugins.lock().await.catalog().clone();
            state.plugins_changed(Some(catalog)).await;
        });
        let _ = tokio::time::timeout(super::PLUGINS_WAIT, change).await;
        let name = (self.plugins.lock().await.catalog().find(&off.id))
            .map_or(off.id.clone(), |plugin| plugin.info.name.clone());
        let message = format!("{name} was turned off: {}", off.why);
        self.to_app(0, &Control::Notice { message }).await;
    }
}

#[cfg(test)]
mod tests;

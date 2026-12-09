//! The plugins' code in the service (31.2f): their processes ([`crate::plugins::host`],
//! `State::plugin_hosts`, which a call of a plugin goes through) and a plugin turned off after
//! its crashes. What their host calls reach of the service, where a call may be made, and the
//! events (31.2g).

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::Duration;

use hive_protocol::Control;
use hive_protocol::plugin::Permissions;
use hive_protocol::plugin::host::{PluginAgent, PluginContext, PluginEvent};
use serde_json::Value as Json;
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::State;
use crate::plugins::calls::{Pending, Service};
use crate::plugins::host::{Code, TurnedOff};
use crate::plugins::manifest::Events;
use crate::plugins::secrets::{Keychain, SECURITY, Secrets};
use crate::states::Agent;

/// How often the plugins' timers are looked at.
const TIMER_TICK: Duration = Duration::from_secs(1);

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
struct Host {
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
            let mut shown: Vec<PluginAgent> = (agents.iter())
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

    fn code(&self, id: &str, event: &PluginEvent) -> Pending<'_, Option<Code>> {
        let (id, event) = (id.to_owned(), event.clone());
        Box::pin(async move { self.state.upgrade()?.plugin_code(&id, &event).await })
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
    fn plugin_service(self: &Arc<Self>, security: &std::path::Path) -> Host {
        let found = Keychain::found(security.to_path_buf());
        Host {
            state: Arc::downgrade(self),
            secrets: found.map(|k| Arc::new(k) as Arc<dyn Secrets>),
        }
    }

    /// Whether `context` is where this service may say a plugin's call is made (31.2g): here,
    /// in a worktree it follows (or none); or in a remote space it knows of, by its host alias,
    /// its worktree a path no longer than one may be. Why not, said to the user.
    pub(super) fn plugin_place(&self, context: &PluginContext) -> Result<(), String> {
        let worktree = context.worktree.as_deref();
        let Some(host) = context.host.as_deref() else {
            let followed = worktree
                .is_none_or(|w| tokio::task::block_in_place(|| self.projects.tree(w)).is_ok());
            return match followed {
                true => Ok(()),
                false => Err("Where the command runs is not a worktree Hive follows".into()),
            };
        };
        let remote = self.settings.get().0.remote;
        let known = remote.hosts.iter().any(|alias| alias == host)
            || remote.joined.iter().any(|joined| joined.alias == host);
        let short = worktree.is_none_or(|w| w.len() <= crate::dirs::PATH_LIMIT);
        match known && short {
            true => Ok(()),
            false => Err("Where the command runs is not a space Hive knows".into()),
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
    async fn plugin_code(&self, id: &str, event: &PluginEvent) -> Option<Code> {
        let sent = self.plugins.lock().await;
        let plugin = sent.catalog().find(id)?;
        let manifest = plugin.enabled()?;
        let wanted = subscribed(&manifest.events, plugin.granted(), event);
        plugin.code().filter(|_| wanted)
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
        if before.as_ref() == Some(&now) {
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

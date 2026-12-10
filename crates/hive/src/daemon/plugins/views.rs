//! The plugins' views and status items (31.2h, `docs/spike/plugins.md` §5.4): what each app
//! shows (`show_plugin_views`), their renders through the plugin's code (`render-view`,
//! `render-status`), checked by [`crate::plugins::view`] before any app sees them, and the
//! actions on them (`plugin_action`). A render is made when a place is newly shown, after an
//! action, when the plugin asks (`refresh-view`), and when the plugins change; each is
//! coalesced and rate-limited by [`crate::plugins::shown`]. Every call is built from the
//! plugin's code as the catalog has it ([`crate::plugins::Plugin::code`]) and made only while
//! the plugins have not changed since ([`crate::plugins::host::Hosts::call_at`]).

use std::collections::BTreeSet;
use std::sync::{Arc, PoisonError, Weak};

use hive_protocol::Control;
use hive_protocol::plugin::host::{PluginCall, PluginContext};
use hive_protocol::plugin::view::{ShownView, ViewContent};

use super::super::State;
use super::super::session::Session;
use crate::plugins::host::Code;
use crate::plugins::shown::{Change, Shown};
use crate::plugins::view;

/// The most renders of one place in a row ([`State::render_place`]): asked again past them, it
/// starts anew.
const PASSES: usize = 16;

/// What a view or status item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    View,
    Status,
}

/// A plugin's view or status item as the catalog has it now: its code, its name, its
/// commands, and the plugins' changes read with it.
struct Found {
    code: Code,
    kind: Kind,
    commands: Vec<String>,
    seen: u64,
}

impl State {
    fn views(&self) -> std::sync::MutexGuard<'_, Shown<Weak<Session>>> {
        self.plugin_views
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// `show_plugin_views`: `session` shows `shown` now. A remote service has no plugins.
    pub(in super::super) async fn show_plugin_views(
        self: &Arc<Self>,
        session: &Arc<Session>,
        shown: Vec<ShownView>,
    ) {
        if self.plugins_dir.is_none() {
            return;
        }
        let known = self.plugin_ids().await;
        let render = {
            let mut views = self.views();
            let change = views.show(session.id, Arc::downgrade(session), shown);
            // Under the views' lock (then the processes'), so two changes are held in order.
            self.hold_plugins(&change, &known);
            change.render
        };
        self.render_places(render);
    }

    /// Every plugin's id, as the catalog has it.
    async fn plugin_ids(&self) -> BTreeSet<String> {
        let sent = self.plugins.lock().await;
        let plugins = sent.catalog().plugins().iter();
        plugins.map(|plugin| plugin.info.id.clone()).collect()
    }

    /// `session` is gone: what it showed is forgotten (nothing to render).
    pub(in super::super) fn plugin_views_gone(&self, session: &Session) {
        let views = &mut *self.views();
        let change = views.forget(session.id);
        self.hold_plugins(&change, &BTreeSet::new());
    }

    /// Holds or lets go of the plugins `change` names: a plugin with a view or status item
    /// shown keeps its process while idle; one not in `known` (the catalog's) is never held.
    fn hold_plugins(&self, change: &Change, known: &BTreeSet<String>) {
        for id in change.hold.iter().filter(|id| known.contains(*id)) {
            self.plugin_hosts.hold(id, true);
        }
        for id in &change.release {
            self.plugin_hosts.hold(id, false);
        }
    }

    /// Renders `places`, each in a task of its own.
    fn render_places(self: &Arc<Self>, places: Vec<ShownView>) {
        for place in places {
            let state = self.clone();
            tokio::spawn(async move { state.render_place(place).await });
        }
    }

    /// Renders the view or status item `view` of `plugin` (every one of it when `None`)
    /// wherever it is shown.
    pub(in super::super) fn refresh_views(self: &Arc<Self>, plugin: &str, view: Option<&str>) {
        let places = self.views().refresh(plugin, view);
        self.render_places(places);
    }

    /// Renders `place` and sends it to every app showing it, then again while one more render
    /// was asked meanwhile, at most [`PASSES`] times in a row; a render the plugins changed
    /// under is made again instead of sent.
    async fn render_place(self: Arc<Self>, place: ShownView) {
        for pass in 1..=PASSES {
            match self.rendered(&place).await {
                Some(content) => {
                    let message = Control::PluginView {
                        place: place.clone(),
                        content,
                    };
                    let showing = self.views().showing(&place);
                    for session in showing.iter().filter_map(Weak::upgrade) {
                        self.reply(&session, 0, &message);
                    }
                }
                None => self.views().again(&place),
            }
            if !self.views().done(&place, pass < PASSES) {
                return;
            }
        }
    }

    /// What `place` shows: its plugin's render, checked (off the runtime's threads); why not,
    /// in the view. Each render starts at its turn ([`Shown::start`]), once the view is known
    /// to be there. `None` when the plugins changed while it rendered: it is to be made again.
    async fn rendered(&self, place: &ShownView) -> Option<ViewContent> {
        let error = |message: String| Some(ViewContent::Error { message });
        let context = PluginContext {
            host: place.host.clone(),
            worktree: place.worktree.clone(),
        };
        if let Err(why) = self.plugin_place(&context, "the view is shown") {
            return error(why);
        }
        let Some(found) = self.plugin_view(&place.plugin, &place.view).await else {
            let named = crate::plugins::clip(&format!("{}.{}", place.plugin, place.view));
            return error(format!("No plugin in use has the view {named:?}"));
        };
        let start = self.views().start(place, tokio::time::Instant::now());
        tokio::time::sleep_until(start).await;
        let view = place.view.clone();
        let call = match found.kind {
            Kind::View => PluginCall::RenderView { view, context },
            Kind::Status => PluginCall::RenderStatus { view, context },
        };
        let hosts = &self.plugin_hosts;
        let done = hosts.call_at(&found.code, call, Some(found.seen)).await;
        if hosts.changes() != found.seen {
            return None;
        }
        let name = found.code.name.clone();
        let value = match done {
            Ok(value) => value,
            Err(failure) => return error(failure.to_string()),
        };
        let (kind, commands) = (found.kind, found.commands);
        let checked = tokio::task::spawn_blocking(move || match kind {
            Kind::View => view::tree(&value).map(|nodes| ViewContent::Tree { nodes }),
            Kind::Status => {
                view::status(&value, &commands).map(|item| ViewContent::Status { item })
            }
        });
        // A check that panicked (never) is why the view shows nothing.
        let checked = (checked.await).unwrap_or_else(|e| Err(e.to_string()));
        Some(checked.unwrap_or_else(|why| ViewContent::Error {
            message: format!("{name}: {why}"),
        }))
    }

    /// The view or status item `view` of the plugin in use `plugin`, as the catalog has it.
    async fn plugin_view(&self, plugin: &str, view: &str) -> Option<Found> {
        let sent = self.plugins.lock().await;
        // Read with the catalog (`Hosts::changes`).
        let seen = self.plugin_hosts.changes();
        let found = sent.catalog().find(plugin)?;
        let manifest = found.enabled()?;
        let is_view = manifest.views.iter().any(|v| v.id == view);
        let is_status = manifest.status.iter().any(|s| s.id == view);
        let kind = match (is_view, is_status) {
            (true, _) => Kind::View,
            (false, true) => Kind::Status,
            (false, false) => return None,
        };
        let commands = (manifest.commands.iter()).map(|c| c.id.clone()).collect();
        Some(Found {
            code: found.code()?,
            kind,
            commands,
            seen,
        })
    }

    /// Whether `view` is a view or status item of the plugin in use `plugin`: then it is
    /// rendered again wherever it is shown (`refresh-view`).
    pub(in super::super) async fn plugin_refresh(
        self: &Arc<Self>,
        plugin: &str,
        view: &str,
    ) -> bool {
        let found = self.plugin_view(plugin, view).await.is_some();
        if found {
            self.refresh_views(plugin, Some(view));
        }
        found
    }

    /// `plugin_action`: the user acted on `action` of the view `view` of `plugin`, at
    /// `context`. Its `on-action` runs (30 s at most); the view is then rendered again, or
    /// `plugin_action_failed` says why it failed.
    pub(in super::super) async fn plugin_action(
        self: &Arc<Self>,
        session: &Session,
        (plugin, view, action): (String, String, String),
        context: PluginContext,
    ) {
        let done = self.acted(&plugin, &view, action, context).await;
        match done {
            Ok(()) => self.refresh_views(&plugin, Some(&view)),
            Err(message) => {
                let failed = Control::PluginActionFailed {
                    plugin,
                    view,
                    message,
                };
                self.reply(session, 0, &failed);
            }
        }
    }

    /// Runs `action` of the view `view` of `plugin` at `context`; why not.
    async fn acted(
        &self,
        plugin: &str,
        view: &str,
        action: String,
        context: PluginContext,
    ) -> Result<(), String> {
        if self.plugins_dir.is_none() {
            return Err("Plugins are this Mac's: a remote host has none".to_owned());
        }
        let action = view::action_id(action)?;
        self.plugin_place(&context, "the action runs")?;
        let found = self.plugin_view(plugin, view).await;
        let Some(found) = found.filter(|found| found.kind == Kind::View) else {
            let named = crate::plugins::clip(&format!("{plugin}.{view}"));
            return Err(format!("No plugin in use has the view {named:?}"));
        };
        let call = PluginCall::OnAction {
            view: view.to_owned(),
            action,
            context,
        };
        let done = self
            .plugin_hosts
            .call_at(&found.code, call, Some(found.seen));
        done.await.map(drop).map_err(|failure| failure.to_string())
    }
}

#[cfg(test)]
mod tests;

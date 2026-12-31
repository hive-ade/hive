//! The requests about Hive's signed list of plugins (39.12f, [`crate::plugins::listed`]): the list,
//! a click on Install or Update of one of it, and what was withdrawn, which a remote service is
//! told by the app (§8). Each change of the list is followed here ([`drive`]): the plugins are read
//! again, so one withdrawn is off, and the servers told again, so a withdrawn one stops.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hive_protocol::Control;
use hive_protocol::plugin::list::{ListRead, ListedPlugin, PluginList, Withdrawal};
use hive_protocol::servers::{ServerFailure, ServerFailureKind as Kind, StoredServer};
use tokio::sync::mpsc;

use super::State;
use super::session::Session;
use crate::plugins::install;
use crate::plugins::listed::lists::{Changed, DAY, now};
use crate::plugins::listed::{Entry, List, shown};
use crate::servers::failure;
use crate::servers::fetch::unchecked;

/// Why a remote service reads no list.
const REMOTE: &str = "Hive's list of plugins is this Mac's: a remote host has none";

/// What the apps were told of the list, and the installs from it.
pub(super) struct Listing {
    /// Each change of the list, until [`drive`] takes them.
    changed: Mutex<Option<mpsc::UnboundedReceiver<Changed>>>,
    /// Whether an app asked for the list: only then is it sent when it changes.
    asked: AtomicBool,
    /// The installs on their way (`None`) and why the last ones failed, by plugin: of listed plugins
    /// alone, so no more than the list has.
    installs: Mutex<BTreeMap<String, Option<ServerFailure>>>,
}

impl Listing {
    pub(super) fn new(changed: mpsc::UnboundedReceiver<Changed>) -> Self {
        Self {
            changed: Mutex::new(Some(changed)),
            asked: AtomicBool::new(false),
            installs: Mutex::default(),
        }
    }

    fn installs(&self) -> MutexGuard<'_, BTreeMap<String, Option<ServerFailure>>> {
        self.installs.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Days since 1970, today.
fn today() -> i64 {
    i64::try_from(now() / DAY).unwrap_or(i64::MAX)
}

impl State {
    fn has_list(&self) -> Result<(), String> {
        let local = self.plugins_dir.is_some();
        local.then_some(()).ok_or_else(|| REMOTE.to_owned())
    }

    /// `read_plugin_list`: the list as Hive has it, then read from the network when it is due; the
    /// app's daily check is told nothing but what changes.
    pub(super) async fn read_plugin_list(self: &Arc<Self>, session: &Session, why: ListRead) {
        if let Err(message) = self.has_list() {
            return self.reply(session, 0, &Control::PluginFailed { message });
        }
        if why != ListRead::Daily {
            self.listing.asked.store(true, Ordering::SeqCst);
            let list = self.plugin_list().await;
            self.reply(session, 0, &Control::PluginList { list });
        }
        let lists = self.server_store.lists().clone();
        if lists.due(why, now()) {
            // How it ends is part of the list.
            tokio::spawn(async move { lists.anew().await });
        }
    }

    /// `install_listed`: installs the plugin `id` of the list in the background, for the click on
    /// a page that said `page`; one on its way already is joined.
    pub(super) async fn install_listed(
        self: &Arc<Self>,
        session: &Session,
        id: String,
        page: String,
    ) {
        let list = self.server_store.lists().list();
        let known = self.has_list().and_then(|()| {
            let known = list.find(&id).map(|_| ());
            known.ok_or_else(|| format!("No plugin {:?} in Hive's list", crate::plugins::clip(&id)))
        });
        if let Err(message) = known {
            return self.reply(session, 0, &Control::PluginFailed { message });
        }
        if self.listing.installs().insert(id.clone(), None) == Some(None) {
            return;
        }
        let state = self.clone();
        tokio::spawn(async move {
            state.tell_listed(&id).await;
            let done = state.installed_listed(&id, &page).await;
            {
                let mut installs = state.listing.installs();
                match done {
                    Ok(()) => installs.remove(&id),
                    Err(why) => installs.insert(id.clone(), Some(why)),
                };
            }
            state.tell_listed(&id).await;
        });
    }

    /// Installs the listed plugin `id`, whose page said `page`: the list read anew first, its files,
    /// then its server's download begun.
    async fn installed_listed(self: &Arc<Self>, id: &str, page: &str) -> Result<(), ServerFailure> {
        let other = |why: String| failure(Kind::Other, why);
        let servers = &self.server_store;
        let read = servers.lists().anew().await;
        let list = servers.lists().list();
        let Some(entry) = list.find(id) else {
            return Err(other(format!("{id} is not in Hive's list any more.")));
        };
        let manifest = entry.manifest.as_ref();
        if let Err(why) = read {
            // The one exception: a language that comes with Hive, by the server the app carries.
            let carried = tokio::task::block_in_place(|| servers.offline(id));
            if carried.is_none() {
                return Err(unchecked(manifest.map_or(id, |m| &m.name), why));
            }
            return tokio::task::block_in_place(|| servers.install_carried(id)).map_err(other);
        }
        let manifest = manifest.map_err(|why| other(format!("{why}.")))?;
        if entry.digest() != page {
            let changed =
                "is not what its page showed any more: look at it again, then install it.";
            return Err(other(format!("{} {changed}", manifest.name)));
        }
        let platform = servers.platform();
        if let Some(why) = shown::taken(entry).or_else(|| shown::unbuilt(entry, platform)) {
            return Err(other(why));
        }
        if !entry.shipped() && !self.has_listed(entry).await {
            self.place_listed(entry).await.map_err(other)?;
        }
        // Its server stays when it is the very one.
        if entry.pin.is_none() || tokio::task::block_in_place(|| servers.has(id)) {
            return Ok(());
        }
        tokio::task::block_in_place(|| servers.install_listed(id)).map_err(other)
    }

    /// Whether the plugin installed is `entry`'s very one.
    async fn has_listed(&self, entry: &Entry) -> bool {
        let sent = self.plugins.lock().await;
        let there = sent.catalog().find(&entry.id);
        there.is_some_and(|there| shown::same(entry, there))
    }

    /// Installs the files of `entry`, in the place of an older version's.
    async fn place_listed(self: &Arc<Self>, entry: &Entry) -> Result<(), String> {
        let (dir, file, _) = self.plugin_places().ok_or(REMOTE)?;
        let befores = self.plugin_befores().await;
        let before = |id: &str| befores.get(id).cloned();
        let checker = crate::plugins::host::program().unwrap_or_default();
        let review = (install::number(), checker.as_path());
        let git = super::plugins::SYSTEM;
        let pending = tokio::task::block_in_place(|| {
            install::review_listed(&dir, &file, entry, &before, review, &git)
        })?;
        let dropped = {
            let _changing = self.plugin_changes.lock().await;
            tokio::task::block_in_place(|| install::confirm(&dir, &file, &pending))?
        };
        // Installed all the same: a secret left behind is told, as for any other update.
        let id = entry.id.clone();
        if let Some(left) = self.plugin_replaced(&file, id, dropped).await {
            self.to_app(0, &left).await;
        }
        Ok(())
    }

    /// The list as the apps are shown it.
    async fn plugin_list(&self) -> PluginList {
        let servers = tokio::task::block_in_place(|| self.server_store.all());
        let lists = self.server_store.lists();
        let (list, reading) = (lists.list(), lists.reading());
        let plugins = self.pages(&list, servers, shown::plugins).await;
        PluginList {
            serial: list.serial,
            made: list.made.clone(),
            old: list.old(today()),
            reading: reading.reading,
            problem: reading.problem,
            plugins,
        }
    }

    /// `pages` of `list`, with what is installed now and `servers`.
    async fn pages<T>(
        &self,
        list: &List,
        servers: Vec<StoredServer>,
        pages: impl FnOnce(&List, &shown::Here) -> T,
    ) -> T {
        let servers = servers
            .into_iter()
            .map(|server| (server.plugin.clone(), server));
        let sent = self.plugins.lock().await;
        let installs = self.listing.installs().clone();
        let here = shown::Here {
            catalog: sent.catalog(),
            servers: &servers.collect(),
            installs: &installs,
            platform: self.server_store.platform(),
        };
        pages(list, &here)
    }

    /// Tells every app the plugin `id` of the list, as it is now.
    async fn tell_listed(&self, id: &str) {
        let servers = tokio::task::block_in_place(|| self.server_store.all());
        self.tell_page(id, servers).await;
    }

    async fn tell_page(&self, id: &str, servers: Vec<StoredServer>) {
        if !self.listing.asked.load(Ordering::SeqCst) {
            return;
        }
        let page = |list: &List, here: &shown::Here| -> Option<ListedPlugin> {
            shown::plugin(list.find(id)?, here)
        };
        let list = self.server_store.lists().list();
        if let Some(plugin) = self.pages(&list, servers, page).await {
            self.to_app(0, &Control::ListedPlugin { plugin }).await;
        }
    }

    /// `server` of the store changed: so did its plugin's page, but not with each part that arrives.
    pub(super) async fn listed_server(&self, server: StoredServer) {
        if server
            .download
            .is_none_or(|download| download.received == 0)
        {
            let id = server.plugin.clone();
            self.tell_page(&id, vec![server]).await;
        }
    }

    /// Everything withdrawn, for the apps and, through them, the remote hosts.
    pub(super) fn withdrawals(&self) -> Control {
        let withdrawals = self.server_store.lists().withdrawals();
        Control::PluginWithdrawals { withdrawals }
    }

    /// `plugin_withdrawals` from the owner's app: a remote service, which reads no list, stops and
    /// refuses those; the local one knows them already.
    pub(super) fn withdrawn_there(&self, withdrawals: Vec<Withdrawal>) {
        if self.has_list().is_err() {
            self.server_store.lists().told(withdrawals);
        }
    }

    /// The list changed so.
    async fn list_changed(self: &Arc<Self>, changed: Changed) {
        if changed == Changed::List {
            // Each withdrawn plugin off, its code and its own server stopped.
            self.reload_plugins().await;
            tokio::task::block_in_place(|| self.server_store.listed());
            if self.has_list().is_ok() {
                self.to_app(0, &self.withdrawals()).await;
            }
        }
        if self.listing.asked.load(Ordering::SeqCst) {
            let list = self.plugin_list().await;
            self.to_app(0, &Control::PluginList { list }).await;
        }
    }
}

/// Follows each change of the list, until the service ends.
pub(super) async fn drive(state: Arc<State>) {
    let taken = state
        .listing
        .changed
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    let Some(mut changes) = taken else {
        return;
    };
    while let Some(mut changed) = changes.recv().await {
        // Those that came together are one.
        while let Ok(next) = changes.try_recv() {
            if next == Changed::List {
                changed = next;
            }
        }
        state.list_changed(changed).await;
    }
}

#[cfg(test)]
mod tests;

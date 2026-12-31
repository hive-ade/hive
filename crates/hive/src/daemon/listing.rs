//! The requests about Hive's signed list of plugins (39.12f, [`crate::plugins::listed`]): the list,
//! a click on Install or Update of one of it, and what was withdrawn, which a remote service is
//! told by the app (§8). Each change of the list is followed here ([`drive`]): the plugins are read
//! again, so one withdrawn is off, and the servers told again, so a withdrawn one stops.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hive_protocol::Control;
use hive_protocol::plugin::list::{ListRead, ListedPlugin, PluginList, Withdrawal};
use hive_protocol::servers::{ServerFailure, ServerFailureKind as Kind, StoredServer};
use tokio::sync::{mpsc, watch};

use super::State;
use super::session::Session;
use crate::code::discover;
use crate::plugins::install;
use crate::plugins::listed::lists::{Changed, DAY, now};
use crate::plugins::listed::{Entry, List, shown};
use crate::servers::failure;
use crate::servers::fetch::{asked, unchecked, unlisted};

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
    /// Of each install on its way, what cancels it; changed only while `installs` is held.
    cancels: Mutex<BTreeMap<String, watch::Sender<bool>>>,
    /// Held from working out what an app is told to sending it, so the last one told is as it is.
    telling: tokio::sync::Mutex<()>,
    /// Days since 1970, today: by the clock, but in a test.
    today: fn() -> i64,
}

impl Listing {
    pub(super) fn new(changed: mpsc::UnboundedReceiver<Changed>) -> Self {
        Self {
            changed: Mutex::new(Some(changed)),
            asked: AtomicBool::new(false),
            installs: Mutex::default(),
            cancels: Mutex::default(),
            telling: tokio::sync::Mutex::default(),
            today,
        }
    }

    fn installs(&self) -> MutexGuard<'_, BTreeMap<String, Option<ServerFailure>>> {
        self.installs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn cancels(&self) -> MutexGuard<'_, BTreeMap<String, watch::Sender<bool>>> {
        self.cancels.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The install of `id` begins: what says that it is cancelled. `None` when one is on its way
    /// already; an error when that one is being cancelled.
    fn begin(&self, id: &str) -> Result<Option<watch::Receiver<bool>>, String> {
        let mut installs = self.installs();
        let mut cancels = self.cancels();
        if let Some(cancel) = cancels.get(id) {
            return match *cancel.borrow() {
                true => Err(format!("{id} is still being cancelled")),
                false => Ok(None),
            };
        }
        installs.insert(id.to_owned(), None);
        let (cancel, cancelled) = watch::channel(false);
        cancels.insert(id.to_owned(), cancel);
        Ok(Some(cancelled))
    }

    /// Why the last install of `id` failed is over: it was installed, updated or removed another
    /// way since, or that has begun. One on its way stays.
    pub(super) fn settled(&self, id: &str) {
        let mut installs = self.installs();
        if matches!(installs.get(id), Some(Some(_))) {
            installs.remove(id);
        }
    }

    /// The install of `id` ended: `why` it failed is kept; a cancelled one did not.
    fn end(&self, id: &str, why: Option<ServerFailure>) {
        let mut installs = self.installs();
        self.cancels().remove(id);
        match why {
            Some(why) => installs.insert(id.to_owned(), Some(why)),
            None => installs.remove(id),
        };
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
    pub(super) fn read_plugin_list(self: &Arc<Self>, session: &Arc<Session>, why: ListRead) {
        if let Err(message) = self.has_list() {
            return self.reply(session, 0, &Control::PluginFailed { message });
        }
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        // Off the frame loop: the first one waits for the user's `PATH`.
        work.spawn(async move {
            if why != ListRead::Daily {
                state.listing.asked.store(true, Ordering::SeqCst);
                let _telling = state.listing.telling.lock().await;
                let list = state.plugin_list().await;
                state.reply(&session, 0, &Control::PluginList { list });
            }
            let lists = state.server_store.lists().clone();
            if lists.due(why, now()) {
                // How it ends is part of the list. Not the session's: others may wait for it.
                tokio::spawn(async move { lists.anew().await });
            }
        });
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
        let mut cancelled = match known.and_then(|()| self.listing.begin(&id)) {
            Ok(Some(cancelled)) => cancelled,
            Ok(None) => return,
            Err(message) => return self.reply(session, 0, &Control::PluginFailed { message }),
        };
        let state = self.clone();
        tokio::spawn(async move {
            tokio::task::block_in_place(|| state.server_store.forget_failure(&id));
            state.tell_listed(&id).await;
            let done = state.installed_listed(&id, &page, &mut cancelled).await;
            let cancelled = *cancelled.borrow();
            if cancelled {
                // Its server's download may have begun since.
                state.server_store.cancel(&id);
            }
            state.listing.end(&id, done.err().filter(|_| !cancelled));
            state.tell_listed(&id).await;
        });
    }

    /// `cancel_listed`: ends the install of the listed plugin `id`, whatever it is doing. The files
    /// of a plugin that are in place by then stay: only its server is not there.
    pub(super) fn cancel_listed(&self, id: &str) {
        if let Some(cancel) = self.listing.cancels().get(id) {
            cancel.send_replace(true);
        }
        self.server_store.cancel(id);
    }

    /// Installs the listed plugin `id`, whose page said `page`: the list read anew first, its files,
    /// then its server's download begun; until it is `cancelled`.
    async fn installed_listed(
        self: &Arc<Self>,
        id: &str,
        page: &str,
        cancelled: &mut watch::Receiver<bool>,
    ) -> Result<(), ServerFailure> {
        let other = |why: String| failure(Kind::Other, why);
        let servers = &self.server_store;
        // Before it may leave the list.
        let name = servers.lists().name(id);
        let read = tokio::select! {
            read = servers.lists().anew() => read,
            () = asked(cancelled) => return Err(other(install::CANCELLED.into())),
        };
        let list = servers.lists().list();
        let Some(entry) = list.find(id) else {
            return Err(unlisted(&name));
        };
        let manifest = entry.manifest.as_ref();
        if let Err(why) = read {
            // The one exception: a language that comes with Hive, by the server the app carries.
            let carried = tokio::task::block_in_place(|| servers.offline(id));
            if carried.is_none() {
                return Err(unchecked(&name, why));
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
        let unbuilt = || shown::unbuilt(entry, platform).map(|why| format!("{why}."));
        if let Some(why) = shown::taken(entry).or_else(unbuilt) {
            return Err(other(why));
        }
        if !entry.shipped() && !self.has_listed(entry).await {
            self.place_listed(entry, cancelled).await.map_err(other)?;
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

    /// Installs the files of `entry`, in the place of an older version's, unless `cancelled`.
    async fn place_listed(
        self: &Arc<Self>,
        entry: &Entry,
        cancelled: &watch::Receiver<bool>,
    ) -> Result<(), String> {
        let (dir, file, _) = self.plugin_places().ok_or(REMOTE)?;
        let befores = self.plugin_befores().await;
        let before = |id: &str| befores.get(id).cloned();
        let checker = crate::plugins::host::program().unwrap_or_default();
        let review = (install::number(), checker.as_path());
        let cancelled = || *cancelled.borrow();
        let git = install::Cancellable {
            system: super::plugins::SYSTEM,
            cancelled: &cancelled,
        };
        let pending = tokio::task::block_in_place(|| {
            install::review_listed(&dir, &file, entry, &before, review, &git)
        })?;
        let dropped = {
            let _changing = self.plugin_changes.lock().await;
            tokio::task::block_in_place(|| match cancelled() {
                true => {
                    install::drop_staged(&pending);
                    Err(install::CANCELLED.to_owned())
                }
                false => install::confirm(&dir, &file, &pending),
            })?
        };
        // Installed all the same: a secret left behind is told, as for any other update.
        let id = entry.id.clone();
        if let Some(left) = self.plugin_replaced(&file, id, dropped).await {
            self.to_app(0, &left).await;
        }
        Ok(())
    }

    /// The list as the apps are shown it.
    async fn plugin_list(self: &Arc<Self>) -> PluginList {
        let servers = tokio::task::block_in_place(|| self.server_store.all());
        let lists = self.server_store.lists();
        let (list, reading) = (lists.list(), lists.reading());
        let plugins = self.pages(&list, servers, shown::plugins).await;
        PluginList {
            serial: list.serial,
            made: list.made.clone(),
            old: list.old((self.listing.today)()),
            reading: reading.reading,
            problem: reading.problem,
            plugins,
        }
    }

    /// `pages` of `list`, with what is installed now and `servers`.
    async fn pages<T>(
        self: &Arc<Self>,
        list: &List,
        servers: Vec<StoredServer>,
        pages: impl FnOnce(&List, &shown::Here) -> T,
    ) -> T {
        let installed = servers.iter().filter(|server| server.installed.is_some());
        let damaged: BTreeSet<String> = tokio::task::block_in_place(|| {
            let damaged = installed.filter(|server| self.server_store.damaged(&server.plugin));
            damaged.map(|server| server.plugin.clone()).collect()
        });
        let servers = servers
            .into_iter()
            .map(|server| (server.plugin.clone(), server));
        let path = discover::search_path(Some(self.users_path().await));
        let settings = self.settings.get().0;
        let home = super::code::home();
        let sent = self.plugins.lock().await;
        let installs = self.listing.installs().clone();
        let here = shown::Here {
            catalog: sent.catalog(),
            servers: &servers.collect(),
            installs: &installs,
            platform: self.server_store.platform(),
            damaged: &damaged,
            code: &settings.code,
            path: &path,
            home: home.as_deref(),
        };
        pages(list, &here)
    }

    /// Tells every app the plugin `id` of the list, as it is now.
    async fn tell_listed(self: &Arc<Self>, id: &str) {
        let _telling = self.listing.telling.lock().await;
        let servers = tokio::task::block_in_place(|| self.server_store.all());
        self.tell_page(id, servers).await;
    }

    async fn tell_page(self: &Arc<Self>, id: &str, servers: Vec<StoredServer>) {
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
    pub(super) async fn listed_server(self: &Arc<Self>, server: StoredServer) {
        if server.download.is_some() {
            // Clicked in the editor, it may be: another install began.
            self.listing.settled(&server.plugin);
        }
        if server
            .download
            .is_none_or(|download| download.received == 0)
        {
            let id = server.plugin.clone();
            let _telling = self.listing.telling.lock().await;
            self.tell_page(&id, vec![server]).await;
        }
    }

    /// Everything withdrawn, for the apps and, through them, the remote hosts.
    pub(super) fn withdrawals(&self) -> Control {
        let (serial, withdrawals) = self.server_store.lists().withdrawals();
        Control::PluginWithdrawals {
            serial,
            withdrawals,
        }
    }

    /// `plugin_withdrawals` from the owner's app: a remote service, which reads no list, stops and
    /// refuses those; the local one knows them already.
    pub(super) fn withdrawn_there(&self, serial: u64, withdrawals: Vec<Withdrawal>) {
        if self.has_list().is_err() {
            self.server_store.lists().told(serial, withdrawals);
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
        self.tell_list().await;
    }

    /// Tells every app the list as it is now, once one asked for it: the plugins of it that are
    /// installed may have changed.
    pub(super) async fn tell_list(self: &Arc<Self>) {
        if self.listing.asked.load(Ordering::SeqCst) {
            let _telling = self.listing.telling.lock().await;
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

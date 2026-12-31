//! What an app is told of the list (39.12f): each plugin as its page shows it, worked out from its
//! manifest with the words of the install dialog, and against what is installed.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::Path;

use hive_protocol::CodeSettings;
use hive_protocol::plugin::PluginSource;
use hive_protocol::plugin::list::{
    ListedMac, ListedNeed, ListedPlugin, ListedServer, ListedUpdate,
};
use hive_protocol::servers::{ServerFailure, ServerVersion, StoredServer};

use super::{Entry, List, Withdrawn, reads};
use crate::code::discover;
use crate::plugins::install::{minus, rank};
use crate::plugins::manifest::language::{Access, Language};
use crate::plugins::{Catalog, Manifest, Plugin, adds, describe};
use crate::servers::Platform;

/// What the page of a plugin is worked out against.
pub struct Here<'a> {
    pub catalog: &'a Catalog,
    /// The servers of the store, by plugin.
    pub servers: &'a BTreeMap<String, StoredServer>,
    /// Those whose files are not all there ([`crate::servers::fetch::Servers::damaged`]).
    pub damaged: &'a BTreeSet<String>,
    /// The installs from the list on their way (`None`), and why the last ones failed.
    pub installs: &'a BTreeMap<String, Option<ServerFailure>>,
    /// This computer's platform, when Hive can download for it.
    pub platform: Option<Platform>,
    /// Where this computer's own servers and programs are looked for: the settings' servers, the
    /// login `PATH` and the user's home.
    pub code: &'a CodeSettings,
    pub path: &'a OsStr,
    pub home: Option<&'a Path>,
}

/// Every plugin of `list`, by id: one that was withdrawn, only while it is installed.
pub fn plugins(list: &List, here: &Here) -> Vec<ListedPlugin> {
    let mut plugins: Vec<_> = list
        .entries()
        .iter()
        .filter_map(|entry| plugin(entry, here))
        .collect();
    plugins.sort_by(|a, b| a.id.cmp(&b.id));
    plugins
}

/// The plugin of `entry` as its page shows it; `None` for one withdrawn that is not installed.
pub fn plugin(entry: &Entry, here: &Here) -> Option<ListedPlugin> {
    let manifest = entry.manifest.as_ref().ok();
    let server = here.servers.get(&entry.id);
    let there = here.catalog.find(&entry.id).filter(|plugin| {
        // One the list installed is its entry's, whatever address that has since.
        let source = plugin.info.source.as_ref();
        plugin.info.listed || source.is_some_and(|source| entry.at(source))
    });
    let installed = match entry.shipped() {
        true => server.and_then(|server| Some(server.installed.as_ref()?.version.clone())),
        false => there.map(|plugin| plugin.info.version.clone()),
    };
    let off = there.and_then(|plugin| plugin.info.withdrawn.clone());
    let withdrawn = off.or_else(|| server?.withdrawn.clone());
    let taken = taken(entry);
    if taken.is_some() && installed.is_none() {
        return None;
    }
    let refused = match &entry.manifest {
        Err(why) => Some(why.clone()),
        Ok(_) => taken.or_else(|| unbuilt(entry, here.platform)),
    };
    let update = match (&refused, manifest) {
        (None, Some(manifest)) => update(entry, manifest, (there, server)),
        _ => None,
    };
    let install = here.installs.get(&entry.id);
    let installing =
        matches!(install, Some(None)) || server.is_some_and(|server| server.download.is_some());
    let listed = there.is_some_and(|plugin| plugin.info.listed);
    let languages = manifest.map(|m| m.languages.iter()).into_iter().flatten();
    let empty = |text: fn(&Manifest) -> &String| manifest.map(text).cloned().unwrap_or_default();
    Some(ListedPlugin {
        id: entry.id.clone(),
        name: manifest.map_or(&entry.id, |m| &m.name).clone(),
        version: empty(|m| &m.version),
        description: empty(|m| &m.description),
        authors: manifest.map(|m| m.authors.clone()).unwrap_or_default(),
        kind: entry.kind,
        languages: languages.map(|language| language.id.clone()).collect(),
        bundled: entry.shipped(),
        notes: entry.notes.clone(),
        added: entry.added.clone(),
        repository: entry.source.as_ref().map(|source| source.url.clone()),
        tag: entry.source.as_ref().map(|source| source.tag.clone()),
        adds: manifest.map(|m| adds(m, m.has_logic())).unwrap_or_default(),
        asks: manifest
            .map(|m| describe(&m.permissions))
            .unwrap_or_default(),
        server: manifest.and_then(|manifest| listed_server(entry, manifest, here)),
        refused,
        withdrawn,
        update: update.filter(|_| installed.is_some()),
        installed,
        listed,
        damaged: here.damaged.contains(&entry.id)
            || there.is_some_and(|plugin| listed && plugin.manifest.is_none()),
        installing,
        failed: (install.cloned().flatten())
            .or_else(|| server?.failed.clone())
            .filter(|_| !installing),
        shown: entry.digest(),
    })
}

/// Why the version `entry` offers was withdrawn.
pub fn taken(entry: &Entry) -> Option<String> {
    let version = entry.manifest.as_ref().ok().map(|m| &m.version);
    let server = entry.pin.as_ref().map(|pin| &pin.version);
    let covers = |withdrawn: &&Withdrawn| {
        // One this Hive cannot read is all of it.
        version.is_none_or(|version| withdrawn.covers(version))
            || server.is_some_and(|version| withdrawn.covers(version))
    };
    let withdrawn = entry.withdrawn.as_ref().filter(covers)?;
    Some(withdrawn.says())
}

/// Why there is nothing to install of `entry` on this computer.
pub fn unbuilt(entry: &Entry, platform: Option<Platform>) -> Option<String> {
    let Some(pin) = &entry.pin else {
        // One of Hive's own is there already; only a server would be installed.
        return (entry.shipped()).then(|| "Hive has no server of it to download".to_owned());
    };
    let build = platform.and_then(|platform| pin.get.get(&platform));
    build
        .is_none()
        .then(|| format!("{} has no build for this computer", pin.name))
}

/// What installing `entry` now would change of what is installed: the plugin `there`, and its
/// `server` in the store.
fn update(
    entry: &Entry,
    manifest: &Manifest,
    (there, server): (Option<&Plugin>, Option<&StoredServer>),
) -> Option<ListedUpdate> {
    let served = entry.pin.is_some()
        && server.is_none_or(|server| server.update || server.installed.is_none());
    if entry.shipped() {
        return served.then(|| ListedUpdate {
            version: entry
                .pin
                .as_ref()
                .map(|pin| pin.version.clone())
                .unwrap_or_default(),
            asks: Vec::new(),
            alone: false,
        });
    }
    let there = there?;
    let another = !same(entry, there);
    // Back to an older one only for what the list installed: the user's own Git plugin may be past it.
    let newer = there.info.listed || rank(&manifest.version) > rank(&there.info.version);
    if !(another && newer || served) {
        return None;
    }
    let asks = describe(&minus(&manifest.permissions, &there.info.permissions));
    let was = there.manifest.as_ref().is_none_or(reads);
    // Its files come from somewhere else than those the user said yes to.
    let moved = matches!(&there.info.source, Some(PluginSource::Git { url, .. }) if !entry.of(url));
    Some(ListedUpdate {
        version: manifest.version.clone(),
        alone: !asks.is_empty() || (was && !reads(manifest)) || moved,
        asks,
    })
}

/// Whether the plugin `there` is `entry`'s very one, as the list installs it.
pub fn same(entry: &Entry, there: &Plugin) -> bool {
    let commit = match &there.info.source {
        Some(PluginSource::Git { commit, .. }) => Some(commit),
        _ => None,
    };
    let named = entry.source.as_ref().map(|source| &source.commit);
    there.info.listed && commit == named && there.manifest.as_ref() == entry.manifest.as_ref().ok()
}

/// The first server of `manifest`'s languages, as Hive downloads it for this computer, and what this
/// computer has of it already.
fn listed_server(entry: &Entry, manifest: &Manifest, here: &Here) -> Option<ListedServer> {
    let language = manifest.languages.first()?;
    let server = &language.server;
    let pin = entry.pin.as_ref();
    let build = pin.and_then(|pin| Some((pin, pin.get.get(&here.platform?)?)));
    let platforms = pin.map(|pin| pin.get.keys()).into_iter().flatten();
    Some(ListedServer {
        name: server.name.clone(),
        license: server.license.clone(),
        home: server.home.clone(),
        reads: server.access == Access::Read,
        offered: build.map(|(pin, download)| ServerVersion {
            version: pin.version.clone(),
            bytes: download.size,
        }),
        platforms: platforms
            .map(|platform| platform.name().to_owned())
            .collect(),
        unpacked: build.map_or(0, |(_, download)| download.unpacked),
        needs: (server.needs.iter())
            .map(|need| ListedNeed {
                program: need.program.clone(),
                name: need.name.clone(),
                url: need.url.clone(),
                found: discover::which(&need.program, here.path).is_some(),
            })
            .collect(),
        mac: mac(language, here),
        setup: server.setup.clone(),
    })
}

/// The server for `language` this computer has of its own.
fn mac(language: &Language, here: &Here) -> Option<ListedMac> {
    let (path, settings) = discover::of_this_computer(here.code, language, here.path, here.home)?;
    Some(ListedMac {
        name: path.file_name()?.to_string_lossy().into_owned(),
        path: path.to_string_lossy().into_owned(),
        version: None,
        settings,
    })
}

#[cfg(test)]
mod tests;

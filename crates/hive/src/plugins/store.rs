//! `~/.hive/plugins.json` (spike §6, §7): for each installed plugin whether it is switched on,
//! where it came from, what the user granted it and the keys of the secrets Hive may keep for
//! it (32.8h). The service's own file (0600, written whole
//! and renamed into place), never the plugin's folder, which an update replaces. Read as
//! untrusted all the same: a file that cannot be read is ignored with a problem (every plugin
//! then off, nothing granted), kept as it is until the next save moves it aside; an entry that
//! is not right is dropped with a problem, the others kept. It also has the languages whose
//! server Hive offered on this Mac, once each (38.21d), and whether the settings from before the
//! languages were plugins were changed (38.21e): keys of their own, never among `plugins`, where an
//! outside plugin may have the id of one of Hive's.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

use hive_protocol::plugin::{Permissions, PluginSource};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use super::manifest::{SETTING_LIMIT, is_host, is_program};
use super::{PLUGIN_LIMIT, clip, is_id};
use crate::changes::open_nonblocking;
use crate::git::read_limited;
use crate::wrapper::write_atomic;

/// The most bytes of `plugins.json`, read or written.
pub const FILE_LIMIT: u64 = 256 * 1024;
/// The most characters of a source's path, URL, ref or commit.
const SOURCE_TEXT_LIMIT: usize = 4096;
/// The most keys of secrets recorded for a plugin: what its manifest declares, and those of an
/// earlier version that could not be deleted yet.
pub const SECRETS_LIMIT: usize = 2 * SETTING_LIMIT;
/// The most languages recorded as offered.
pub const OFFERED_LIMIT: usize = 256;
/// Their key.
const OFFERED: &str = "offered";
/// Whether today's settings were changed ([`Installed::languages_changed`]).
const CHANGED: &str = "languages_changed";

/// One installed plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub enabled: bool,
    pub source: PluginSource,
    #[serde(default)]
    pub granted: Permissions,
    /// The keys of the `secret` settings Hive may keep in the Keychain for it (R32.5.13): its
    /// manifest's when installed or updated, and those of an earlier version still there.
    /// Removing the plugin deletes each, whatever its manifest says then.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub secrets: BTreeSet<String>,
    /// Whether Hive's list installed this version, from its Git address (39.12f): its manifest may
    /// say what only the list's may. Gone with an update from anywhere else.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_list: bool,
}

impl Entry {
    /// Whether Hive's list installed it (39.12f).
    pub fn listed(&self) -> bool {
        self.from_list || self.source == PluginSource::List {}
    }
}

/// The file's content.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installed {
    #[serde(default)]
    pub plugins: BTreeMap<String, Entry>,
    /// The languages whose server was offered in the editor, by id.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub offered: BTreeSet<String>,
    /// Whether the settings from before the languages were plugins were changed (38.21e): once on
    /// this Mac. An older Hive that saves the file drops it, and the change is made again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub languages_changed: bool,
}

impl Installed {
    /// The plugins Hive's list installed (39.12f).
    pub fn listed(&self) -> BTreeSet<String> {
        let listed = self.plugins.iter().filter(|(_, entry)| entry.listed());
        listed.map(|(id, _)| id.clone()).collect()
    }

    /// Reads `file`: a missing one is empty; one that cannot be used is empty too, with why.
    /// Each entry is read on its own: one that is not right (its shape, its id, its source, a
    /// grant) is dropped with a problem, the others kept.
    pub fn load(file: &Path) -> (Self, Vec<String>) {
        match parse(file) {
            Ok(read) => read,
            Err(e) if e.kind() == io::ErrorKind::NotFound => (Self::default(), Vec::new()),
            Err(e) => (Self::default(), vec![ignoring(&e.to_string())]),
        }
    }

    /// Writes `file` whole (0600), its folder made when missing. A file there that cannot be
    /// used is first moved aside to `plugins.json.corrupt`, so the user's grants are never lost
    /// by saving over them.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let json = serde_json::to_vec_pretty(self)?;
        fits(&json)?;
        if parse(file).is_err_and(|e| e.kind() != io::ErrorKind::NotFound) {
            // Renamed, never copied: a link is moved as itself, never followed.
            std::fs::rename(file, file.with_extension("json.corrupt"))?;
        }
        write(file, &json)
    }

    /// Why `id` cannot be installed from `source` (spike §7.1): it is already installed from
    /// another one. The same place again (a folder, a dev folder, a Git URL) is an update, and so
    /// is what Hive's list names now (`listed`) of a plugin it installed, wherever that is.
    pub fn taken(&self, id: &str, (source, listed): (&PluginSource, bool)) -> Option<String> {
        let entry = self.plugins.get(id)?;
        if listed && entry.listed() {
            return None;
        }
        let from = match place(&entry.source) {
            "" => "Hive's list",
            place => place,
        };
        (place(&entry.source) != place(source)).then(|| {
            format!(
                "{id} is already installed from {}: remove it first",
                clip(from)
            )
        })
    }
}

/// Records in `file` that `language`'s server was offered; nothing is written when it was
/// already. The rest of the file stays as it is, whatever it holds: a file that cannot be used
/// is left alone, with why.
pub fn offer(file: &Path, language: &str) -> io::Result<()> {
    amend(file, &|json| add_offered(json, language))
}

/// Records in `file`, as [`offer`] does, that today's settings were changed (38.21e), and that
/// each of `answered`, a language turned off that has no plugin, was offered.
pub fn changed(file: &Path, answered: &[String]) -> io::Result<()> {
    amend(file, &|json| {
        for language in answered {
            add_offered(json, language)?;
        }
        json.insert(CHANGED.to_owned(), true.into());
        Ok(())
    })
}

/// Whether `file` says which plugins there are: right, or not there (none are).
pub fn usable(file: &Path) -> io::Result<()> {
    match parse(file) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Adds `language` to those offered.
fn add_offered(json: &mut Map<String, Json>, language: &str) -> io::Result<()> {
    let offered = (json.entry(OFFERED)).or_insert_with(|| Json::Array(Vec::new()));
    let Json::Array(offered) = offered else {
        return Err(io::Error::other("plugins.json is not as Hive writes it"));
    };
    if offered.iter().any(|id| id == language) {
        return Ok(());
    }
    if offered.len() >= OFFERED_LIMIT {
        return Err(io::Error::other(format!(
            "plugins.json already names {OFFERED_LIMIT} languages offered"
        )));
    }
    offered.push(language.into());
    Ok(())
}

/// Changes `file`'s JSON by `change`, the rest kept as it is; written only when that changes it.
fn amend(file: &Path, change: &dyn Fn(&mut Map<String, Json>) -> io::Result<()>) -> io::Result<()> {
    let before = match read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Json::Object(Map::new()),
        Err(e) => return Err(e),
    };
    let Json::Object(mut json) = before.clone() else {
        return Err(io::Error::other("plugins.json is not as Hive writes it"));
    };
    change(&mut json)?;
    let json = Json::Object(json);
    match json == before {
        true => Ok(()),
        false => write(file, &serde_json::to_vec_pretty(&json)?),
    }
}

/// Whether `json` may be the file.
fn fits(json: &[u8]) -> io::Result<()> {
    match json.len() as u64 > FILE_LIMIT {
        true => Err(io::Error::other(format!(
            "plugins.json would be larger than {FILE_LIMIT} bytes"
        ))),
        false => Ok(()),
    }
}

/// Writes `json` as `file` whole (0600), its folder made when missing.
fn write(file: &Path, json: &[u8]) -> io::Result<()> {
    fits(json)?;
    let make = |dir: &Path| {
        crate::mode::folder(std::fs::DirBuilder::new().recursive(true), 0o700).create(dir)
    };
    file.parent().map_or(Ok(()), make)?;
    write_atomic(file, json, 0o600)
}

/// The folder or URL a source names; none for Hive's list, which holds all of such a plugin.
pub fn place(source: &PluginSource) -> &str {
    match source {
        PluginSource::List {} => "",
        PluginSource::Folder { path } | PluginSource::Dev { path } => path,
        PluginSource::Git { url, .. } => url,
    }
}

/// The problem of a file that cannot be used.
fn ignoring(why: &str) -> String {
    format!(
        "Ignoring ~/.hive/plugins.json: {}. Every plugin is off until it is saved again.",
        clip(why)
    )
}

/// `file` read: its entries and the problems of those dropped; `Err` when the file itself
/// cannot be used (missing, not a regular file, too large, not a JSON object holding a
/// `plugins` object).
fn parse(file: &Path) -> io::Result<(Installed, Vec<String>)> {
    let bytes = read(file)?;
    let json: Json = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
    let entries = match json.get("plugins") {
        None if json.is_object() => &Map::new(),
        Some(Json::Object(entries)) => entries,
        _ => {
            return Err(io::Error::other(
                "not a JSON object with a \"plugins\" object",
            ));
        }
    };
    let mut problems = Vec::new();
    if entries.len() > PLUGIN_LIMIT {
        problems.push(format!(
            "plugins.json: only the first {PLUGIN_LIMIT} plugins are read"
        ));
    }
    let offered = json.get(OFFERED).and_then(Json::as_array);
    let offered = offered.into_iter().flatten().filter_map(Json::as_str);
    let mut read = Installed {
        offered: (offered.filter(|id| is_id(id)))
            .take(OFFERED_LIMIT)
            .map(str::to_owned)
            .collect(),
        languages_changed: json.get(CHANGED) == Some(&Json::Bool(true)),
        ..Installed::default()
    };
    for (id, value) in entries.iter().take(PLUGIN_LIMIT) {
        let entry = serde_json::from_value::<Entry>(value.clone()).map_err(|e| e.to_string());
        match entry.and_then(|entry| check(id, &entry).map(|()| entry)) {
            Ok(entry) => {
                read.plugins.insert(id.clone(), entry);
            }
            Err(why) => problems.push(format!(
                "plugins.json: {} is ignored: {}",
                clip(id),
                clip(&why)
            )),
        }
    }
    Ok((read, problems))
}

/// `file`'s bytes: a regular file (a link is never followed) of at most [`FILE_LIMIT`].
fn read(file: &Path) -> io::Result<Vec<u8>> {
    let mut opened = open_nonblocking(file)?;
    if !opened.metadata()?.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    read_limited(&mut opened, FILE_LIMIT)
}

/// Whether an entry read from the file is right: an id, an absolute folder or an `https` URL,
/// grants in the manifest's own shapes, and secrets' keys that are ids.
fn check(id: &str, entry: &Entry) -> Result<(), String> {
    if !is_id(id) {
        return Err("not a plugin's id".into());
    }
    let text = |value: &str| {
        !value.is_empty()
            && value.len() <= SOURCE_TEXT_LIMIT
            && !value.chars().any(char::is_control)
    };
    let source_ok = match &entry.source {
        PluginSource::Folder { path } | PluginSource::Dev { path } => {
            text(path) && Path::new(path).is_absolute()
        }
        PluginSource::Git {
            url,
            reference,
            commit,
        } => text(url) && url.starts_with("https://") && text(reference) && text(commit),
        PluginSource::List {} => true,
    };
    if !source_ok {
        return Err("its source is not an absolute folder or an https URL".into());
    }
    let granted = &entry.granted;
    let hosts = granted.network.iter().all(|host| is_host(host));
    if !hosts || !granted.process.iter().all(|program| is_program(program)) {
        return Err("a grant is not a host or a program's name".into());
    }
    let keys = entry.secrets.iter().all(|key| is_id(key));
    if !keys || entry.secrets.len() > SECRETS_LIMIT {
        return Err(format!(
            "its secrets are not at most {SECRETS_LIMIT} settings' keys"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;

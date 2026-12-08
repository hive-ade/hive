//! `~/.hive/plugins.json` (spike §6, §7): for each installed plugin whether it is switched on,
//! where it came from and what the user granted it. The service's own file (0600, written whole
//! and renamed into place), never the plugin's folder, which an update replaces. Read as
//! untrusted all the same: a file that cannot be read is ignored with a problem (every plugin
//! then off, nothing granted), and kept as it is until the next save.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use hive_protocol::plugin::{Permissions, PluginSource};
use serde::{Deserialize, Serialize};

use super::manifest::{is_host, is_program};
use super::{PLUGIN_LIMIT, clip, is_id};
use crate::changes::open_nonblocking;
use crate::git::read_limited;
use crate::wrapper::write_atomic;

/// The most bytes of `plugins.json`, read or written.
pub const FILE_LIMIT: u64 = 256 * 1024;
/// The most characters of a source's path, URL, ref or commit.
const SOURCE_TEXT_LIMIT: usize = 4096;

/// One installed plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub enabled: bool,
    pub source: PluginSource,
    #[serde(default)]
    pub granted: Permissions,
}

/// The file's content.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installed {
    #[serde(default)]
    pub plugins: BTreeMap<String, Entry>,
}

impl Installed {
    /// Reads `file`: a missing one is empty; one that cannot be used is empty too, with why.
    /// An entry that is not right (its id, its source, a grant) is dropped with a problem.
    pub fn load(file: &Path) -> (Self, Vec<String>) {
        let bytes = match read(file) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (Self::default(), Vec::new()),
            Err(e) => return (Self::default(), vec![ignoring(&e.to_string())]),
        };
        let mut read: Self = match serde_json::from_slice(&bytes) {
            Ok(read) => read,
            Err(e) => return (Self::default(), vec![ignoring(&e.to_string())]),
        };
        let mut problems = Vec::new();
        if read.plugins.len() > PLUGIN_LIMIT {
            problems.push(format!(
                "plugins.json: only the first {PLUGIN_LIMIT} plugins are read"
            ));
            let kept = read.plugins.into_iter().take(PLUGIN_LIMIT);
            read.plugins = kept.collect();
        }
        read.plugins.retain(|id, entry| match check(id, entry) {
            Ok(()) => true,
            Err(why) => {
                problems.push(format!("plugins.json: {} is ignored: {why}", clip(id)));
                false
            }
        });
        (read, problems)
    }

    /// Writes `file` whole (0600), its folder made when missing.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let json = serde_json::to_vec_pretty(self)?;
        if json.len() as u64 > FILE_LIMIT {
            return Err(io::Error::other(format!(
                "plugins.json would be larger than {FILE_LIMIT} bytes"
            )));
        }
        let make = |dir: &Path| {
            crate::mode::folder(std::fs::DirBuilder::new().recursive(true), 0o700).create(dir)
        };
        file.parent().map_or(Ok(()), make)?;
        write_atomic(file, &json, 0o600)
    }

    /// Why `id` cannot be installed from `source` (spike §7.1): it is already installed from
    /// another one. The same place again (a folder, a dev folder, a Git URL) is an update.
    pub fn taken(&self, id: &str, source: &PluginSource) -> Option<String> {
        let entry = self.plugins.get(id)?;
        (place(&entry.source) != place(source)).then(|| {
            format!(
                "{id} is already installed from {}: remove it first",
                clip(place(&entry.source))
            )
        })
    }
}

/// The folder or URL a source names.
pub fn place(source: &PluginSource) -> &str {
    match source {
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

/// `file`'s bytes: a regular file (a link is never followed) of at most [`FILE_LIMIT`].
fn read(file: &Path) -> io::Result<Vec<u8>> {
    let mut opened = open_nonblocking(file)?;
    if !opened.metadata()?.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    read_limited(&mut opened, FILE_LIMIT)
}

/// Whether an entry read from the file is right: an id, an absolute folder or an `https` URL,
/// and grants in the manifest's own shapes.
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
    };
    if !source_ok {
        return Err("its source is not an absolute folder or an https URL".into());
    }
    let granted = &entry.granted;
    let hosts = granted.network.iter().all(|host| is_host(host));
    if !hosts || !granted.process.iter().all(|program| is_program(program)) {
        return Err("a grant is not a host or a program's name".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests;

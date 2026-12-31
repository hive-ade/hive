//! The languages in use (38.21b, `docs/spike/plugins-languages.md` §3.4): those of the plugins
//! the user has on, then those that come with Hive ([`crate::plugins::shipped`]), and which of
//! them a file is of. The order: the settings' own `code.servers`, a marker (the nearest folder
//! above the file with, say, a `deno.json`), the file's name.

use std::path::{Component, Path};
use std::sync::{Arc, LazyLock};

use hive_protocol::CodeSettings;

use super::discover::{matches, turned_off};
use crate::plugins::manifest::Language;
use crate::plugins::manifest::language::Access;
use crate::plugins::shipped;

/// A language in use, and the plugin it is of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plugged {
    /// Its plugin's id and name.
    pub plugin: String,
    pub plugin_name: String,
    /// Whether it comes with Hive.
    pub shipped: bool,
    /// Whether Hive's list installed it, and says where its server is downloaded from (39.12f).
    pub listed: bool,
    pub language: Language,
}

impl Plugged {
    /// Whether its server only reads the project, so it may start limited to it (38.21b2).
    pub fn reads(&self) -> bool {
        self.language.server.access == Access::Read
    }

    /// Whether Hive may keep a copy of its server: it comes with Hive, or from Hive's list.
    /// Another author's plugin never runs one, whatever its id.
    pub fn stored(&self) -> bool {
        self.shipped || self.listed
    }
}

/// The languages in use, in the order they are looked at: a language's id and its name are one
/// language's only. Cloned freely: it is one shared list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Languages(Arc<[Arc<Plugged>]>);

/// Hive's own, read once.
static SHIPPED: LazyLock<Languages> = LazyLock::new(|| {
    let languages = shipped::manifests().flat_map(|manifest| {
        let (plugin, plugin_name) = (manifest.id, manifest.name);
        manifest.languages.into_iter().map(move |language| {
            Arc::new(Plugged {
                plugin: plugin.clone(),
                plugin_name: plugin_name.clone(),
                shipped: true,
                listed: false,
                language,
            })
        })
    });
    Languages(languages.collect())
});

/// Those that come with Hive alone.
impl Default for Languages {
    fn default() -> Self {
        SHIPPED.clone()
    }
}

impl Languages {
    /// The plugins' languages `theirs`, then Hive's. One with the id or the name (in any case)
    /// of a language of Hive's or of an earlier one is not used: its plugin's id and why.
    pub fn new(theirs: Vec<Plugged>) -> (Self, Vec<(String, String)>) {
        let (mut used, mut refused) = (Vec::<Arc<Plugged>>::new(), Vec::new());
        for new in theirs {
            let same = |other: &&Arc<Plugged>| {
                let (other, new) = (&other.language, &new.language);
                other.id == new.id || other.name.to_lowercase() == new.name.to_lowercase()
            };
            match SHIPPED.0.iter().chain(&used).find(same) {
                Some(other) => {
                    let whose = if other.shipped { "Hive" } else { &other.plugin };
                    let (id, name) = (&other.language.id, &other.language.name);
                    let why = format!(
                        "languages: {} ({}) is not used: {id} ({name}) is {whose}'s",
                        new.language.id, new.language.name
                    );
                    refused.push((new.plugin, why));
                }
                None => used.push(Arc::new(new)),
            }
        }
        used.extend(SHIPPED.0.iter().cloned());
        (Self(used.into()), refused)
    }

    /// Every one, in order.
    pub fn iter(&self) -> impl Iterator<Item = &Arc<Plugged>> {
        self.0.iter()
    }

    /// The language `id`, with its plugin and its server; `None` for one of the settings alone
    /// and for one that [`turned_off`] leaves out.
    pub fn get(&self, code: &CodeSettings, id: &str) -> Option<&Arc<Plugged>> {
        let known = self.iter().find(|l| l.language.id == id);
        known.filter(|l| usable(code, l))
    }

    /// Whether a server of Hive's language `id` is looked for in each project.
    pub fn in_projects(&self, id: &str) -> bool {
        let known = self.iter().find(|l| l.shipped && l.language.id == id);
        known.is_some_and(|l| {
            let server = &l.language.server;
            server.project.is_some() || server.existing.iter().any(|e| e.project.is_some())
        })
    }

    /// The language's name to show ("Rust"); a language of the settings alone shows its id.
    pub fn name(&self, id: &str) -> String {
        let known = self.iter().find(|l| l.language.id == id);
        known.map_or(id, |l| &*l.language.name).to_owned()
    }

    /// The language of the file `path` (relative) of the worktree `root`, by its id (spike
    /// §3.4): that of the first server of `code` whose files match its name; else, of the
    /// languages whose files match it, the one with a marker in the nearest folder above it,
    /// inside the worktree; else the first without markers. `None` for a file of no known
    /// language. Looks for the markers on the disk only when a language with markers takes
    /// files of that name.
    pub fn pick(&self, code: &CodeSettings, root: &Path, path: &str) -> Option<String> {
        let name = path.rsplit('/').next().unwrap_or(path);
        let own = (code.servers.iter()).find(|s| s.files.iter().any(|f| matches(f, name)));
        if let Some(own) = own {
            return Some(own.language.clone());
        }
        let serving: Vec<&Plugged> = (self.iter().map(AsRef::as_ref))
            .filter(|l| usable(code, l) && l.language.files.iter().any(|f| takes(f, name)))
            .collect();
        let (marked, plain): (Vec<_>, Vec<_>) =
            (serving.into_iter()).partition(|l| !l.language.markers.is_empty());
        let found = marker(&marked, root, Path::new(path)).or(plain.first().copied());
        found.map(|l| l.language.id.clone())
    }
}

/// Whether `language` may serve a file as `code` is: a plugin never turns on a language of
/// Hive's that the user turned off ([`turned_off`]), nor does one of Hive's own with markers,
/// which takes the files of another (Deno's are TypeScript's).
fn usable(code: &CodeSettings, language: &Plugged) -> bool {
    let itself = language.shipped && language.language.markers.is_empty();
    itself || !turned_off(code, &language.language.files)
}

/// The first of `marked` with a marker in the nearest folder above the file `path` that has
/// one, `root` the last looked at. A marker only chooses among the languages in use: it never
/// names a program. Nothing outside the worktree chooses: a linked marker is none, and a folder
/// that a link takes outside `root` ends the search.
fn marker<'l>(marked: &[&'l Plugged], root: &Path, path: &Path) -> Option<&'l Plugged> {
    if marked.is_empty() {
        return None;
    }
    let real = root.canonicalize().ok()?;
    // Never outside the worktree, whatever the path.
    let inside = (path.components()).all(|part| matches!(part, Component::Normal(_)));
    let folders = path.ancestors().skip(1).filter(|_| inside);
    // A folder not on the disk (yet) holds none.
    let folders = folders.filter_map(|folder| root.join(folder).canonicalize().ok());
    let mut folders = folders.take_while(|folder| folder.starts_with(&real));
    folders.find_map(|folder| {
        let is_there = |marker: &String| {
            let meta = std::fs::symlink_metadata(folder.join(marker));
            meta.is_ok_and(|meta| meta.is_file())
        };
        let marks = |l: &&&Plugged| l.language.markers.iter().any(is_there);
        marked.iter().find(marks).copied()
    })
}

/// Whether a language's pattern takes the file `name`: `*.ext` every name with that ending (a
/// file named `.ts` too, as Hive's own table always did), else the whole name.
fn takes(pattern: &str, name: &str) -> bool {
    match pattern.strip_prefix('*') {
        Some(ending) => name.ends_with(ending),
        None => pattern == name,
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests;

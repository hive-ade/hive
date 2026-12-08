//! Plugins (31.2a, `docs/spike/plugins.md`, approved 2026-12-08): the model every other plugin
//! task builds on. A plugin is a folder, `~/.hive/plugins/<id>/` (made at start, 0700), with a
//! manifest, `hive-plugin.json` ([`manifest`]); what the user switched on, where each came from
//! and what they granted is `~/.hive/plugins.json` ([`store`]).
//!
//! Every folder goes through the same check (spike §7.1, [`check`]), the one `hive plugin
//! check <folder>` runs: no link anywhere, at most [`FILE_COUNT`] files and folders and
//! [`FOLDER_LIMIT`] bytes in all, the manifest valid and within [`MANIFEST_LIMIT`], and every
//! file it declares there and within its own limit. A plugin that fails is listed with its
//! problems and never loaded; the service never fails for one. The WebAssembly component's own
//! check (its imports and exports) is 31.2f's.
//!
//! The service sends the app the list (`plugins`) and every problem (`plugin_problems`) after
//! the themes, and again when they change ([`Sent`]); a remote service has no plugins.

pub mod manifest;
pub mod store;

use std::collections::{BTreeMap, btree_map};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use hive_protocol::Control;
use hive_protocol::plugin::{Permissions, PluginInfo, PluginProblem, PluginSource};
use serde_json::Value as Json;

use crate::changes::open_nonblocking;
use crate::git::read_limited;
pub use manifest::Manifest;
pub use store::{Entry, Installed};

/// The most characters of a plugin's id (`^[a-z0-9][a-z0-9-]{0,47}$`).
pub const ID_LIMIT: usize = 48;
/// The most characters of a plugin's name and of a label.
pub const NAME_LIMIT: usize = 64;
/// The most bytes of the manifest.
pub const MANIFEST_LIMIT: u64 = 64 * 1024;
/// The most bytes of `plugin.wasm`.
pub const WASM_LIMIT: u64 = 32 * 1024 * 1024;
/// The most bytes of a grammar file (spike §5.1); a theme file's is the theme folder's
/// ([`crate::theme::FILE_LIMIT`]).
pub const GRAMMAR_FILE_LIMIT: u64 = 64 * 1024;
/// The most bytes of a whole plugin folder.
pub const FOLDER_LIMIT: u64 = 64 * 1024 * 1024;
/// The most files and folders in a plugin folder, itself not counted.
pub const FILE_COUNT: usize = 256;
/// The most folders deep a plugin folder goes.
pub const DEPTH_LIMIT: usize = 8;
/// The most plugins read: those of the folder by id, and those loaded in place.
pub const PLUGIN_LIMIT: usize = 64;
/// The most problems kept of one plugin, and of the folder's names that are not ids.
pub const PROBLEM_LIMIT: usize = 32;
/// The most ids kept while the folder is listed: those read, then enough of the ignored ones
/// to name in their (clipped) problem. [`PLUGIN_LIMIT`] + [`PROBLEM_LIMIT`], written out: a
/// mutated sum would keep more unseen.
const KEPT: usize = 96;
/// The most characters of a value quoted in a problem.
pub const QUOTE_LIMIT: usize = 80;
/// The plugin's code, at the folder's root.
pub const WASM: &str = "plugin.wasm";

/// `~/.hive/plugins`, beside the settings file `settings`.
pub fn dir(settings: &Path) -> PathBuf {
    settings.with_file_name("plugins")
}

/// `~/.hive/plugins.json`, beside the settings file `settings`.
pub fn file(settings: &Path) -> PathBuf {
    settings.with_file_name("plugins.json")
}

/// The folder at start, private (0700); one there already keeps its mode.
pub fn make(dir: &Path) -> io::Result<()> {
    crate::mode::folder(fs::DirBuilder::new().recursive(true), 0o700).create(dir)
}

/// A plugin's id: `^[a-z0-9][a-z0-9-]{0,47}$`. Also a command's, view's, status item's and
/// setting's id.
pub fn is_id(id: &str) -> bool {
    let first = id.bytes().next();
    first.is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && id.len() <= ID_LIMIT
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// `text`, cut at [`QUOTE_LIMIT`] characters with `…`.
pub fn clip(text: &str) -> String {
    match text.char_indices().nth(QUOTE_LIMIT) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

/// `value` as JSON, clipped, for a problem.
fn quote(value: &Json) -> String {
    clip(&value.to_string())
}

/// A folder checked (spike §7.1).
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    /// The manifest as read; `None` when there is none to read.
    pub manifest: Option<Manifest>,
    /// Whether the folder has `plugin.wasm`.
    pub code: bool,
    /// Every problem, each `<file>: <what>`, at most [`PROBLEM_LIMIT`] and a count of the rest.
    pub problems: Vec<String>,
}

impl Checked {
    /// Whether it may be loaded: a manifest and no problem.
    pub fn usable(&self) -> bool {
        self.manifest.is_some() && self.problems.is_empty()
    }
}

/// Checks the plugin folder `folder`, reading nothing outside it and following no link.
pub fn check(folder: &Path) -> Checked {
    let mut problems = Vec::new();
    let (files, whole) = walk(folder, &mut problems);
    // A walk stopped at a limit has not seen every file: the manifest is still read (the
    // author sees its problems too), the declared files are not looked for.
    let (manifest, mut more) = if files.contains_key(manifest::FILE) || !whole {
        match read(&folder.join(manifest::FILE), MANIFEST_LIMIT) {
            Ok(bytes) => manifest::parse(&bytes),
            Err(e) => (None, vec![format!("{}: {e}", manifest::FILE)]),
        }
    } else {
        (None, vec![format!("{}: there is none", manifest::FILE)])
    };
    problems.append(&mut more);
    let code = files.contains_key(WASM);
    if let Some(manifest) = manifest.as_ref().filter(|_| whole) {
        let theme_limit = crate::theme::FILE_LIMIT;
        let declared = (manifest.grammars.iter().map(|f| (f, GRAMMAR_FILE_LIMIT)))
            .chain(manifest.themes.iter().map(|f| (f, theme_limit)));
        for (file, limit) in declared {
            let missing = format!("{file}: there is none, and {} names it", manifest::FILE);
            problems.extend(size(&files, file, limit, Some(missing)));
        }
        let missing = manifest.has_logic().then(|| {
            format!("{WASM}: there is none, and the manifest's commands, views, status items or events need it")
        });
        problems.extend(size(&files, WASM, WASM_LIMIT, missing));
    }
    Checked {
        manifest,
        code,
        problems: capped(problems),
    }
}

/// The problem of the declared file `file`: larger than `limit`, or missing (`missing` says
/// so when it is needed).
fn size(
    files: &BTreeMap<String, u64>,
    file: &str,
    limit: u64,
    missing: Option<String>,
) -> Option<String> {
    match files.get(file) {
        Some(len) if *len > limit => Some(format!("{file}: larger than {limit} bytes")),
        Some(_) => None,
        None => missing,
    }
}

/// `problems`, the first [`PROBLEM_LIMIT`] and a count of the rest.
fn capped(mut problems: Vec<String>) -> Vec<String> {
    if problems.len() > PROBLEM_LIMIT {
        let more = problems.len() - PROBLEM_LIMIT;
        problems.truncate(PROBLEM_LIMIT);
        problems.push(format!("… and {more} more"));
    }
    problems
}

/// The regular files of `folder` (relative, `/`-separated) with their sizes, walked without
/// following a link, at most [`DEPTH_LIMIT`] folders below it; it stops at the first entry past
/// [`FILE_COUNT`] or past [`FOLDER_LIMIT`] bytes, so no folder makes it read for long. `false`
/// when it stopped so.
fn walk(folder: &Path, problems: &mut Vec<String>) -> (BTreeMap<String, u64>, bool) {
    let mut files = BTreeMap::new();
    match fs::symlink_metadata(folder) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => {
            problems.push("the plugin is not a folder (links are not followed)".into());
            return (files, true);
        }
        Err(e) => {
            problems.push(format!("can't read the plugin's folder: {e}"));
            return (files, true);
        }
    }
    let (mut count, mut bytes) = (0usize, 0u64);
    let mut pending = vec![(String::new(), 0usize)];
    while let Some((at, depth)) = pending.pop() {
        let entries = match fs::read_dir(folder.join(&at)) {
            Ok(entries) => entries,
            Err(e) => {
                problems.push(format!("{}: {e}", shown(&at)));
                continue;
            }
        };
        let mut names: Vec<_> = Vec::new();
        for entry in entries {
            // Bounded by the input: one more than the limit is enough to say so.
            if count + names.len() > FILE_COUNT {
                break;
            }
            match entry {
                Ok(entry) => names.push(entry),
                Err(e) => problems.push(format!("{}: {e}", shown(&at))),
            }
        }
        names.sort_by_key(fs::DirEntry::file_name);
        for entry in names {
            count += 1;
            if count > FILE_COUNT {
                problems.push(format!("more than {FILE_COUNT} files and folders"));
                return (files, false);
            }
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                let name = entry.file_name().to_string_lossy().into_owned();
                problems.push(format!("{}: a file name that is not UTF-8", clip(&name)));
                continue;
            };
            let path = if at.is_empty() {
                name
            } else {
                format!("{at}/{name}")
            };
            let meta = match fs::symlink_metadata(entry.path()) {
                Ok(meta) => meta,
                Err(e) => {
                    problems.push(format!("{}: {e}", clip(&path)));
                    continue;
                }
            };
            let kind = meta.file_type();
            if kind.is_symlink() {
                problems.push(format!("{}: a link (a plugin holds no links)", clip(&path)));
            } else if kind.is_dir() && depth >= DEPTH_LIMIT {
                problems.push(format!(
                    "{}: more than {DEPTH_LIMIT} folders deep",
                    clip(&path)
                ));
            } else if kind.is_dir() {
                pending.push((path, depth + 1));
            } else if !kind.is_file() {
                problems.push(format!("{}: not a regular file", clip(&path)));
            } else {
                bytes = bytes.saturating_add(meta.len());
                if bytes > FOLDER_LIMIT {
                    problems.push(format!("the plugin is larger than {FOLDER_LIMIT} bytes"));
                    return (files, false);
                }
                files.insert(path, meta.len());
            }
        }
    }
    (files, true)
}

/// A folder of the plugin as a problem names it.
fn shown(at: &str) -> String {
    if at.is_empty() {
        "the plugin's folder".into()
    } else {
        clip(at)
    }
}

/// `path`'s bytes: opened only while it is a regular file (a link or a FIFO swapped in after
/// the walk is neither followed nor waited on), at most `limit` of them.
pub fn read(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut file = open_nonblocking(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    read_limited(&mut file, limit)
        .map_err(|_| io::Error::other(format!("larger than {limit} bytes")))
}

/// One plugin of the catalog.
#[derive(Debug, Clone, PartialEq)]
pub struct Plugin {
    /// Where its files are: `~/.hive/plugins/<id>`, or a dev plugin's own folder.
    pub dir: PathBuf,
    /// Its manifest, when it is usable.
    pub manifest: Option<Manifest>,
    /// What the app is sent; `granted` already within what the manifest asks.
    pub info: PluginInfo,
}

impl Plugin {
    /// The manifest of a plugin in use (switched on and usable).
    pub fn enabled(&self) -> Option<&Manifest> {
        self.manifest.as_ref().filter(|_| self.info.enabled)
    }

    /// What it was granted, within what it asks.
    pub fn granted(&self) -> &Permissions {
        &self.info.granted
    }
}

/// Every plugin as read, and the problems.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Catalog {
    plugins: Vec<Plugin>,
    problems: Vec<PluginProblem>,
}

impl Catalog {
    /// The plugins of `dir` (`~/.hive/plugins`) and the dev ones of `file` (`plugins.json`),
    /// each checked. A missing folder has none.
    pub fn read(dir: &Path, file: &Path) -> Self {
        let (installed, problems) = Installed::load(file);
        let mut catalog = Self {
            plugins: Vec::new(),
            problems: problems.into_iter().map(|line| problem("", line)).collect(),
        };
        let mut found: BTreeMap<String, PathBuf> = BTreeMap::new();
        for (id, entry) in &installed.plugins {
            if let PluginSource::Dev { path } = &entry.source {
                found.insert(id.clone(), PathBuf::from(path));
            }
        }
        let entries = match fs::read_dir(dir) {
            Ok(entries) => Some(entries),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => {
                catalog.folder_problem(format!("Can't read ~/.hive/plugins: {e}"));
                None
            }
        };
        let (mut bad, mut dropped) = (0usize, 0usize);
        // Bounded by the input: every entry is looked at once.
        for entry in entries.into_iter().flatten().filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            // Hidden: an install in progress (31.2i) or the system's own (`.DS_Store`).
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            if !is_id(&name) {
                bad += 1;
                if bad <= PROBLEM_LIMIT {
                    catalog.folder_problem(format!(
                        "~/.hive/plugins/{}: a plugin's folder is named by its id: lower case letters, digits and '-'",
                        clip(&name)
                    ));
                }
            } else {
                match found.entry(name) {
                    btree_map::Entry::Occupied(dev) => {
                        let name = dev.key();
                        catalog.problems.push(problem(
                            name,
                            format!("~/.hive/plugins/{name} is not read while {name} is loaded from its own folder (dev)"),
                        ));
                    }
                    btree_map::Entry::Vacant(slot) => {
                        slot.insert(path);
                        // The first ones by id are kept, and enough more to name in the
                        // problem: no folder fills the memory.
                        if found.len() > KEPT && found.pop_last().is_some() {
                            dropped += 1;
                        }
                    }
                }
            }
        }
        if bad > PROBLEM_LIMIT {
            catalog.folder_problem(format!("… and {} more", bad - PROBLEM_LIMIT));
        }
        let ignored: Vec<String> = found.keys().skip(PLUGIN_LIMIT).cloned().collect();
        if !ignored.is_empty() {
            found.retain(|id, _| !ignored.contains(id));
            let more = if dropped > 0 {
                format!(" and {dropped} more")
            } else {
                String::new()
            };
            catalog.folder_problem(format!(
                "Only {PLUGIN_LIMIT} plugins are read: {}{more} ignored",
                clip(&ignored.join(", "))
            ));
        }
        for (id, plugin_dir) in found {
            let plugin = catalog.plugin(&id, plugin_dir, installed.plugins.get(&id));
            catalog.plugins.push(plugin);
        }
        for id in installed.plugins.keys() {
            if !catalog.plugins.iter().any(|plugin| plugin.info.id == *id) {
                catalog.problems.push(problem(
                    id,
                    format!("plugins.json names {id}, which is not in ~/.hive/plugins"),
                ));
            }
        }
        catalog
    }

    fn folder_problem(&mut self, line: String) {
        self.problems.push(problem("", line));
    }

    /// The plugin `id` of `dir`, checked, as `entry` installed it (none: copied by hand).
    fn plugin(&mut self, id: &str, dir: PathBuf, entry: Option<&Entry>) -> Plugin {
        let checked = check(&dir);
        let mut problems = checked.problems.clone();
        if let Some(read) = checked
            .manifest
            .as_ref()
            .filter(|m| !m.id.is_empty() && m.id != id)
        {
            problems.push(format!(
                "{}: id is {}, but the plugin's folder is {id}",
                manifest::FILE,
                read.id
            ));
        }
        let usable = checked.manifest.is_some() && problems.is_empty();
        let manifest = checked.manifest.filter(|_| usable);
        let read = manifest.clone().unwrap_or_else(|| empty(id));
        let asked = &read.permissions;
        let info = PluginInfo {
            id: id.to_owned(),
            name: if read.name.is_empty() {
                id.to_owned()
            } else {
                read.name.clone()
            },
            version: read.version.clone(),
            description: read.description.clone(),
            source: entry.map(|entry| entry.source.clone()),
            enabled: usable && entry.is_some_and(|entry| entry.enabled),
            usable,
            permissions: asked.clone(),
            granted: entry
                .map(|entry| entry.granted.within(asked))
                .unwrap_or_default(),
            contributes: read.contributions(checked.code),
        };
        let problems = problems.into_iter().map(|line| problem(id, line));
        self.problems.extend(problems);
        Plugin {
            dir,
            manifest,
            info,
        }
    }

    /// Every plugin, by id.
    pub fn plugins(&self) -> &[Plugin] {
        &self.plugins
    }

    /// The plugins in use: switched on and usable.
    pub fn enabled(&self) -> impl Iterator<Item = &Plugin> {
        self.plugins
            .iter()
            .filter(|plugin| plugin.enabled().is_some())
    }

    /// The `plugins` message.
    pub fn list(&self) -> Control {
        let plugins = self.plugins.iter().map(|plugin| plugin.info.clone());
        Control::Plugins {
            plugins: plugins.collect(),
        }
    }

    /// The `plugin_problems` message.
    pub fn problems(&self) -> Control {
        Control::PluginProblems {
            problems: self.problems.clone(),
        }
    }
}

/// A plugin's problem.
fn problem(plugin: &str, message: String) -> PluginProblem {
    PluginProblem {
        plugin: plugin.to_owned(),
        message,
    }
}

/// The manifest of a plugin that cannot be read: nothing but its id.
fn empty(id: &str) -> Manifest {
    Manifest {
        id: id.to_owned(),
        name: String::new(),
        version: String::new(),
        api: manifest::API,
        description: String::new(),
        authors: Vec::new(),
        repository: None,
        permissions: Permissions::default(),
        grammars: Vec::new(),
        themes: Vec::new(),
        servers: Vec::new(),
        commands: Vec::new(),
        views: Vec::new(),
        status: Vec::new(),
        layout: Vec::new(),
        events: manifest::Events::default(),
        settings: Vec::new(),
    }
}

/// The catalog in use and the last `plugins` and `plugin_problems` the apps were sent.
#[derive(Debug)]
pub struct Sent {
    catalog: Catalog,
    list: Control,
    problems: Control,
}

/// No plugin.
impl Default for Sent {
    fn default() -> Self {
        let catalog = Catalog::default();
        Self {
            list: catalog.list(),
            problems: catalog.problems(),
            catalog,
        }
    }
}

impl Sent {
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// What a new app is sent: the list, then the problems.
    pub fn messages(&self) -> [&Control; 2] {
        [&self.list, &self.problems]
    }

    /// Takes `catalog` (read again); the messages that differ from the ones last sent.
    pub fn update(&mut self, catalog: Catalog) -> Vec<Control> {
        let (list, problems) = (catalog.list(), catalog.problems());
        self.catalog = catalog;
        let mut changed = Vec::new();
        for (sent, now) in [(&mut self.list, list), (&mut self.problems, problems)] {
            if *sent != now {
                *sent = now.clone();
                changed.push(now);
            }
        }
        changed
    }
}

/// What the install dialog says a permission does (spike §6), one line each.
pub fn describe(permissions: &Permissions) -> Vec<String> {
    let mut lines = Vec::new();
    if permissions.files {
        lines.push("Read files in your projects' worktrees".to_owned());
    }
    if !permissions.network.is_empty() {
        lines.push(format!("Connect to {}", and(&permissions.network)));
    }
    if !permissions.process.is_empty() {
        lines.push(format!("Run {}", and(&permissions.process)));
    }
    if permissions.agents {
        lines.push("See your agents' states, titles and activity".to_owned());
    }
    if permissions.notify {
        lines.push("Show notifications".to_owned());
    }
    lines
}

/// `a`, `a and b`, `a, b and c`.
fn and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// What a manifest adds, in words: `1 grammar, 2 themes, code`.
fn adds(manifest: &Manifest, code: bool) -> String {
    let counted = [
        (manifest.grammars.len(), "grammar"),
        (manifest.themes.len(), "theme"),
        (manifest.servers.len(), "language server"),
        (manifest.commands.len(), "command"),
        (manifest.views.len(), "view"),
        (manifest.status.len(), "status item"),
        (manifest.layout.len(), "layout change"),
        (manifest.settings.len(), "setting"),
    ];
    let mut parts: Vec<String> = counted
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, what)| format!("{n} {what}{}", if *n == 1 { "" } else { "s" }))
        .collect();
    if code {
        parts.push("code".into());
    }
    if parts.is_empty() {
        "nothing".into()
    } else {
        parts.join(", ")
    }
}

/// `hive plugin check <folder>` (spike §7.1, §8): checks `folder` as installing it would,
/// `installed` (`plugins.json`) saying whether its id is taken by another source, and writes
/// what it found to `out`. `Ok(false)` when it has a problem.
pub fn check_command(folder: &Path, installed: &Path, out: &mut dyn Write) -> io::Result<bool> {
    let checked = check(folder);
    let mut problems = checked.problems.clone();
    let place = crate::paths::canonical(folder).unwrap_or_else(|_| folder.to_owned());
    let source = PluginSource::Folder {
        path: place.to_string_lossy().into_owned(),
    };
    let mut lines = Vec::new();
    if let Some(manifest) = &checked.manifest {
        let (installed, _) = Installed::load(installed);
        problems.extend(installed.taken(&manifest.id, &source));
        let (id, version, name) = (&manifest.id, &manifest.version, &manifest.name);
        lines.push(format!("{id} {version}: {name}"));
        lines.push(format!("adds: {}", adds(manifest, checked.code)));
        let asks = describe(&manifest.permissions).into_iter();
        lines.extend(asks.map(|line| format!("asks: {line}")));
    }
    lines.extend(problems.iter().map(|line| format!("problem: {line}")));
    lines.push(match problems.len() {
        0 => "ok".to_owned(),
        1 => "1 problem".to_owned(),
        n => format!("{n} problems"),
    });
    for line in lines {
        // A file's name or value never moves the terminal's cursor or colours.
        let line: String = line
            .chars()
            .map(|c| if crate::adapter::invisible(c) { ' ' } else { c })
            .collect();
        writeln!(out, "{line}")?;
    }
    Ok(problems.is_empty())
}

#[cfg(test)]
mod tests;

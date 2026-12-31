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

pub mod calls;
pub mod grammar;
pub mod host;
pub mod install;
pub mod layout;
pub mod listed;
pub mod manifest;
pub mod secrets;
pub mod shipped;
pub mod shown;
pub mod store;
pub mod view;

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use hive_protocol::Control;
use hive_protocol::plugin::view::{PluginStatusInfo, PluginViewInfo, StatusSide, ViewPlace};
use hive_protocol::plugin::{
    Granted, LayoutSettings, Permissions, PluginAsk, PluginCommand, PluginGrammar, PluginInfo,
    PluginPermission, PluginProblem, PluginSource,
};
use serde_json::Value as Json;

use crate::changes::open_nonblocking;
use crate::code::discover::PluginServer;
use crate::code::languages::{Languages, Plugged};
use crate::git::read_limited;
pub use manifest::{Manifest, Origin};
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
/// The most bytes of the grammars in use sent to the app, all plugins' together (31.2b), well
/// within a frame ([`hive_protocol::MAX_PAYLOAD`]): 2 MiB, written out (a mutated product would
/// still cap the grammars, only lower).
pub const GRAMMARS_SENT_LIMIT: usize = 2_097_152;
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
    /// Whether the walk saw all of it: no limit of files, bytes or depth reached (a dev
    /// plugin's folder is watched only then, 31.2i).
    pub bounded: bool,
    /// The grammars that passed their checks (31.2b), in the manifest's order.
    pub grammars: Vec<PluginGrammar>,
}

impl Checked {
    /// Whether it may be loaded: a manifest and no problem.
    pub fn usable(&self) -> bool {
        self.manifest.is_some() && self.problems.is_empty()
    }
}

/// Checks the plugin folder `folder`, reading nothing outside it and following no link.
pub fn check(folder: &Path) -> Checked {
    check_from(folder, Origin::Outside)
}

/// [`check`] of a folder from `origin`: what its `languages` may say depends on it (38.21b).
pub fn check_from(folder: &Path, origin: Origin) -> Checked {
    let (mut problems, mut grammars) = (Vec::new(), Vec::new());
    let mut deep = false;
    let (files, whole) = walk(folder, &mut problems, &mut deep);
    // A walk stopped at a limit has not seen every file: the manifest is still read (the
    // author sees its problems too), the declared files are not looked for.
    let (manifest, mut more) = if files.contains_key(manifest::FILE) || !whole {
        match read(&folder.join(manifest::FILE), MANIFEST_LIMIT) {
            Ok(bytes) => manifest::parse_from(&bytes, origin),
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
        // A grammar is read and checked whole (31.2b): its shape, limits and patterns.
        for file in &manifest.grammars {
            if files
                .get(file)
                .is_some_and(|len| *len <= GRAMMAR_FILE_LIMIT)
            {
                let parsed = read(&folder.join(file), GRAMMAR_FILE_LIMIT)
                    .map_err(|e| vec![format!("{file}: {e}")])
                    .and_then(|bytes| grammar::parse(&manifest.id, file, &bytes));
                match parsed {
                    Ok(grammar) => grammars.push(grammar),
                    Err(mut lines) => problems.append(&mut lines),
                }
            }
        }
        problems.extend(grammar::clashes(&grammars));
        // A theme is checked as the themes folder's are (28.16 §5): a file that can't be used
        // or a value ignored; its id must fit a theme's, and what it extends be one it may
        // (31.2c).
        for file in &manifest.themes {
            problems.extend(theme_id(&manifest.id, file));
            if files.get(file).is_some_and(|len| *len <= theme_limit) {
                match read(&folder.join(file), theme_limit) {
                    Ok(bytes) => {
                        let (errors, parent) = crate::theme::errors(file, &bytes);
                        problems.extend(errors);
                        let parent = parent.as_deref();
                        let (id, themes) = (&manifest.id, &manifest.themes);
                        problems.extend(parent.and_then(|p| extends(id, themes, file, p)));
                    }
                    Err(e) => problems.push(format!("{file}: {e}")),
                }
            }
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
        bounded: whole && !deep,
        grammars,
    }
}

/// The id of the plugin `plugin`'s theme file `file` (`themes/<name>.json`):
/// `<plugin>.<name>`.
pub fn theme_of(plugin: &str, file: &str) -> Option<String> {
    let name = file.strip_prefix("themes/")?.strip_suffix(".json")?;
    Some(format!("{plugin}.{name}"))
}

/// The problem of the plugin `plugin`'s theme `file` whose id is longer than a theme's
/// (31.2c): the settings name a theme by an id of at most [`crate::theme::NAME_LIMIT`].
fn theme_id(plugin: &str, file: &str) -> Option<String> {
    let id = theme_of(plugin, file)?;
    let most = crate::theme::NAME_LIMIT;
    (id.len() > most).then(|| {
        format!(
            "{file}: its theme's id {id} is longer than {most} characters: name the file shorter"
        )
    })
}

/// The problem of the theme `file` of the plugin `id`, whose theme files are `themes`,
/// extending `parent` (spike §5.2): a built-in, a user's theme (which only the user's Mac has)
/// or one of the plugin's own, never another plugin's. `<plugin>.<name>` is read as a plugin's.
pub fn extends(id: &str, themes: &[String], file: &str, parent: &str) -> Option<String> {
    let (plugin, _) = parent.split_once('.')?;
    let own = themes
        .iter()
        .any(|f| theme_of(id, f).as_deref() == Some(parent));
    if plugin != id {
        Some(format!(
            "{file}: extends {parent}, another plugin's theme: a plugin's theme extends a built-in, a theme of yours or one of its own"
        ))
    } else if !own {
        Some(format!(
            "{file}: extends {parent}, which is not one of the {} file's themes",
            manifest::FILE
        ))
    } else {
        None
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
/// when it stopped so; `deep` says whether a folder past [`DEPTH_LIMIT`] was left out.
fn walk(
    folder: &Path,
    problems: &mut Vec<String>,
    deep: &mut bool,
) -> (BTreeMap<String, u64>, bool) {
    let mut files = BTreeMap::new();
    match fs::symlink_metadata(folder) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => {
            problems.push("the plugin is not a folder (links are not followed)".into());
            return (files, true);
        }
        Err(e) => {
            problems.push(format!("cannot read the plugin's folder: {e}"));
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
        // Bounded by the input: one more than the limit is enough to say so. An entry the
        // system fails to list is not there for the check (and never copied, 31.2i).
        let room = (FILE_COUNT + 1).saturating_sub(count);
        let mut names: Vec<_> = entries.take(room).filter_map(Result::ok).collect();
        names.sort_by_key(fs::DirEntry::file_name);
        for entry in names {
            count += 1;
            if count > FILE_COUNT {
                problems.push(format!("more than {FILE_COUNT} files and folders"));
                return (files, false);
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.contains(char::REPLACEMENT_CHARACTER) {
                problems.push(format!("{}: a file name that is not UTF-8", clip(&name)));
                continue;
            }
            let path = if at.is_empty() {
                name
            } else {
                format!("{at}/{name}")
            };
            // Gone since it was listed: as a file that is not regular.
            match fs::symlink_metadata(entry.path()) {
                Ok(meta) if meta.is_symlink() => {
                    problems.push(format!("{}: a link (a plugin holds no links)", clip(&path)));
                }
                Ok(meta) if meta.is_dir() && depth >= DEPTH_LIMIT => {
                    *deep = true;
                    problems.push(format!(
                        "{}: more than {DEPTH_LIMIT} folders deep",
                        clip(&path)
                    ));
                }
                Ok(meta) if meta.is_dir() => pending.push((path, depth + 1)),
                Ok(meta) if meta.is_file() => {
                    bytes = bytes.saturating_add(meta.len());
                    if bytes > FOLDER_LIMIT {
                        problems.push(format!("the plugin is larger than {FOLDER_LIMIT} bytes"));
                        return (files, false);
                    }
                    files.insert(path, meta.len());
                }
                _ => problems.push(format!("{}: not a regular file", clip(&path))),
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

/// `path`'s bytes, at most `limit` of them, opened only while it is a regular file: the file
/// itself swapped for a link or a FIFO after the walk is neither followed nor waited on
/// (`O_NOFOLLOW`, non-blocking). A folder above it swapped for a link IS followed: the walk's
/// "no links" holds for what it saw, not for a folder changed under it afterwards.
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
    /// Whether its folder's walk saw all of it ([`Checked::bounded`]).
    pub bounded: bool,
    /// Its grammars, when it is usable (31.2b).
    pub grammars: Vec<PluginGrammar>,
    /// Whether Hive's list installed it (39.12f), so its server may be downloaded.
    pub listed: bool,
}

impl Plugin {
    /// The manifest of a plugin in use: switched on, usable (`manifest` is there only for a
    /// usable one), not turned off for its crashes (31.2f) and not withdrawn (39.12f).
    pub fn enabled(&self) -> Option<&Manifest> {
        let on = self.info.enabled && self.info.stopped.is_none() && self.info.withdrawn.is_none();
        self.manifest.as_ref().filter(|_| on)
    }

    /// What it was granted, within what it asks.
    pub fn granted(&self) -> &Permissions {
        &self.info.granted
    }

    /// Its code, when it is in use (31.2f, 31.2g): what a call of it runs, with its grants and
    /// declared settings.
    pub fn code(&self) -> Option<host::Code> {
        let manifest = self.enabled()?;
        Some(host::Code {
            id: self.info.id.clone(),
            name: self.info.name.clone(),
            wasm: self.dir.join(WASM),
            granted: self.info.granted.clone(),
            settings: manifest.settings.clone(),
        })
    }
}

/// Whether plugin `now` is `before` turned off for its crashes, nothing else of it changed
/// (31.2m): its calls are refused while it is off, so what was read before of the other plugins
/// still holds ([`host::Hosts::retain`]).
pub fn only_stopped(before: Option<&Plugin>, now: Option<&Plugin>) -> bool {
    let (Some(before), Some(now)) = (before, now) else {
        return false;
    };
    let mut was = before.clone();
    was.info.stopped.clone_from(&now.info.stopped);
    now.info.stopped.is_some() && was == *now
}

/// Every plugin as read, and the problems.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Catalog {
    plugins: Vec<Plugin>,
    problems: Vec<PluginProblem>,
    /// The grammars of the plugins in use, as the app is sent them (31.2b).
    grammars: Vec<PluginGrammar>,
    /// The languages of the plugins in use, then Hive's (38.21b).
    languages: Languages,
    /// How many of `problems` are the plugins' own, as read: the others follow from which
    /// plugins are in use ([`Catalog::in_use`]).
    read: usize,
}

impl Catalog {
    /// The plugins of `dir` (`~/.hive/plugins`) and the dev ones of `file` (`plugins.json`),
    /// each checked. A missing folder has none.
    pub fn read(dir: &Path, file: &Path) -> Self {
        let (installed, problems) = Installed::load(file);
        let mut catalog = Self {
            plugins: Vec::new(),
            problems: problems.into_iter().map(|line| problem("", line)).collect(),
            grammars: Vec::new(),
            languages: Languages::default(),
            read: 0,
        };
        // Loaded in place: always read (`plugins.json` holds at most PLUGIN_LIMIT), never
        // pushed out by folders copied by hand.
        let mut dev: BTreeMap<String, PathBuf> = BTreeMap::new();
        for (id, entry) in &installed.plugins {
            if let PluginSource::Dev { path } = &entry.source {
                dev.insert(id.clone(), PathBuf::from(path));
            }
        }
        let mut found: BTreeMap<String, PathBuf> = BTreeMap::new();
        let entries = match fs::read_dir(dir) {
            Ok(entries) => Some(entries),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => {
                catalog.folder_problem(format!("Cannot read ~/.hive/plugins: {e}"));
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
            } else if dev.contains_key(&name) {
                catalog.problems.push(problem(
                    &name,
                    format!("~/.hive/plugins/{name} is not read while {name} is loaded from its own folder (dev)"),
                ));
            } else {
                found.insert(name, path);
                // The first ones by id are kept, and enough more to name in the problem: no
                // folder fills the memory.
                if found.len() > KEPT && found.pop_last().is_some() {
                    dropped += 1;
                }
            }
        }
        if bad > PROBLEM_LIMIT {
            catalog.folder_problem(format!("… and {} more", bad - PROBLEM_LIMIT));
        }
        let room = PLUGIN_LIMIT.saturating_sub(dev.len());
        let ignored: Vec<String> = found.keys().skip(room).cloned().collect();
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
        found.append(&mut dev);
        for (id, plugin_dir) in found {
            let plugin = catalog.plugin(&id, plugin_dir, installed.plugins.get(&id));
            catalog.plugins.push(plugin);
        }
        for id in installed.plugins.keys() {
            if !catalog.plugins.iter().any(|plugin| plugin.info.id == *id) {
                // Its folder may be there, past the plugins read.
                let why = if fs::symlink_metadata(dir.join(id)).is_ok() {
                    format!("{id} is not read: only {PLUGIN_LIMIT} plugins are read")
                } else {
                    format!("plugins.json names {id}, which is not in ~/.hive/plugins")
                };
                catalog.problems.push(problem(id, why));
            }
        }
        catalog.read = catalog.problems.len();
        catalog.in_use();
        catalog
    }

    /// What follows from which plugins are in use, worked out again: the grammars and languages
    /// used, and the problems of those not used and of a layout change naming another plugin's
    /// element that no plugin in use has (31.2e).
    fn in_use(&mut self) {
        self.problems.truncate(self.read);
        self.use_grammars();
        self.use_languages();
        let refused = layout::problems(self);
        self.problems.extend(refused);
    }

    fn folder_problem(&mut self, line: String) {
        self.problems.push(problem("", line));
    }

    /// The grammars of the plugins in use, by plugin id: one whose name an earlier one has
    /// already, or one of whose file names an earlier one takes first (see [`grammar::hides`]),
    /// or past [`GRAMMARS_SENT_LIMIT`] bytes in all, is not used, with a problem.
    fn use_grammars(&mut self) {
        let mut room = GRAMMARS_SENT_LIMIT;
        let mut used: Vec<PluginGrammar> = Vec::new();
        for plugin in self.plugins.iter().filter(|p| p.enabled().is_some()) {
            for grammar in &plugin.grammars {
                let name = grammar.name.to_lowercase();
                let named = used.iter().find(|other| other.name.to_lowercase() == name);
                let named = named.map(|other| {
                    let what = clip(&grammar.name);
                    format!("{what} is {}'s ({})", other.plugin, other.name)
                });
                // A file name an earlier plugin's grammar takes first (the same, or one its
                // `*.<ending>` covers): the editor would never use this one for it.
                let earlier = used.iter().flat_map(|other| {
                    (other.files.iter()).map(move |f| (f.as_str(), other.plugin.as_str()))
                });
                let taken = named.or_else(|| {
                    let mut files = grammar.files.iter();
                    files.find_map(|pattern| grammar::hidden(pattern, earlier.clone()))
                });
                let size = serde_json::to_vec(grammar).map_or(usize::MAX, |json| json.len());
                let why = match (taken, room.checked_sub(size)) {
                    (Some(why), _) => why,
                    (None, None) => {
                        format!(
                            "the grammars in use are at most {GRAMMARS_SENT_LIMIT} bytes in all"
                        )
                    }
                    (None, Some(left)) => {
                        room = left;
                        used.push(grammar.clone());
                        continue;
                    }
                };
                let line = format!("{}: not used: {why}", grammar.file);
                self.problems.push(problem(&plugin.info.id, line));
            }
        }
        self.grammars = used;
    }

    /// The languages of the plugins in use (38.21b), by plugin id, each server with only the
    /// programs the user granted (`process`, as [`Catalog::servers`]): one left with none is no
    /// language in use, and one that is another's is not used, with a problem
    /// ([`Languages::new`]).
    fn use_languages(&mut self) {
        let mut theirs = Vec::new();
        for plugin in self.enabled() {
            let declared = plugin.enabled().map(|m| m.languages.iter()).into_iter();
            for language in declared.flatten() {
                let mut language = language.clone();
                language.server.keep(&plugin.granted().process);
                // One of Hive's list may have its server downloaded (39.12f).
                let listed = plugin.listed && !language.server.get.is_empty();
                if language.server.is_here() || listed {
                    theirs.push(Plugged {
                        plugin: plugin.info.id.clone(),
                        plugin_name: plugin.info.name.clone(),
                        shipped: false,
                        listed,
                        language,
                    });
                }
            }
        }
        let (languages, refused) = Languages::new(theirs);
        self.languages = languages;
        let refused = refused.into_iter();
        self.problems
            .extend(refused.map(|(id, why)| problem(&id, why)));
    }

    /// The plugin `id` of `dir`, checked, as `entry` installed it (none: copied by hand).
    fn plugin(&mut self, id: &str, dir: PathBuf, entry: Option<&Entry>) -> Plugin {
        let listed = entry.is_some_and(Entry::listed);
        let origin = match entry.map(|entry| &entry.source) {
            Some(PluginSource::Dev { .. }) => Origin::Dev,
            _ if listed => Origin::Listed,
            _ => Origin::Outside,
        };
        let checked = check_from(&dir, origin);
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
        // What was read of it is shown even when it can't be used; only a manifest that
        // could not be read at all leaves nothing but the id.
        let read = checked.manifest.clone().unwrap_or_else(|| empty(id));
        let manifest = checked.manifest.filter(|_| usable);
        let grammars = if usable { checked.grammars } else { Vec::new() };
        let asked = &read.permissions;
        let granted = (entry.map(|entry| entry.granted.within(asked))).unwrap_or_default();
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
            // The user's switch as stored; in use only when usable too (`Plugin::enabled`).
            enabled: entry.is_some_and(|entry| entry.enabled),
            usable,
            permissions: asked.clone(),
            granted: granted.clone(),
            contributes: read.contributions(checked.code),
            adds: adds(&read, checked.code),
            asks: asks(asked, &granted),
            commands: (read.commands.iter())
                .map(|command| PluginCommand {
                    id: command.id.clone(),
                    label: command.label.clone(),
                    view: command.view.clone(),
                })
                .collect(),
            stopped: None,
            withdrawn: None,
            views: (read.views.iter()).map(view_info).collect(),
            status: (read.status.iter()).map(status_info).collect(),
        };
        let problems = problems.into_iter().map(|line| problem(id, line));
        self.problems.extend(problems);
        Plugin {
            dir,
            manifest,
            info,
            bounded: checked.bounded,
            grammars,
            listed,
        }
    }

    /// Every plugin, by id.
    pub fn plugins(&self) -> &[Plugin] {
        &self.plugins
    }

    /// The folders of the dev plugins to watch (31.2i), so their edits are read again: those
    /// whose walk saw all of their folder; one that reached a limit (files, bytes, depth) could
    /// hold anything.
    pub fn watched(&self) -> Vec<PathBuf> {
        let dev = self.plugins.iter().filter(|plugin| {
            matches!(plugin.info.source, Some(PluginSource::Dev { .. })) && plugin.bounded
        });
        dev.map(|plugin| plugin.dir.clone()).collect()
    }

    /// The plugin `id`.
    pub fn find(&self, id: &str) -> Option<&Plugin> {
        self.plugins.iter().find(|plugin| plugin.info.id == id)
    }

    /// Why each plugin of `stopped` (by id) was turned off for its crashes (31.2f); every other
    /// one is not. One turned off gives up its grammars and its elements (31.2m).
    pub fn set_stopped(&mut self, stopped: &BTreeMap<String, String>) {
        for plugin in &mut self.plugins {
            plugin.info.stopped = stopped.get(&plugin.info.id).cloned();
        }
        self.in_use();
    }

    /// Turns off each plugin whose version `list` withdrew, saying why (39.12f).
    pub fn set_withdrawn(&mut self, list: &listed::List) {
        for plugin in &mut self.plugins {
            let info = &mut plugin.info;
            let source = info.source.as_ref();
            let withdrawn = source.and_then(|from| list.withdrawn(&info.id, &info.version, from));
            info.withdrawn = withdrawn.map(listed::Withdrawn::says);
        }
        self.in_use();
    }

    /// The plugins in use: switched on and usable.
    pub fn enabled(&self) -> impl Iterator<Item = &Plugin> {
        self.plugins
            .iter()
            .filter(|plugin| plugin.enabled().is_some())
    }

    /// The themes of the plugins in use, to read, and every plugin's id (31.2c, spike §5.2).
    pub fn themes(&self) -> crate::theme::Plugins {
        let themes = self.enabled().filter_map(|plugin| {
            let manifest = plugin.enabled()?;
            Some(crate::theme::PluginThemes {
                id: plugin.info.id.clone(),
                name: plugin.info.name.clone(),
                dir: plugin.dir.clone(),
                files: manifest.themes.clone(),
            })
        });
        crate::theme::Plugins {
            themes: themes.filter(|plugin| !plugin.files.is_empty()).collect(),
            known: self.plugins.iter().map(|p| p.info.id.clone()).collect(),
        }
    }

    /// The language servers of the plugins in use (31.2c, spike §5.3): only those whose program
    /// the user granted (`process`).
    pub fn servers(&self) -> Vec<PluginServer> {
        let mut servers = Vec::new();
        for plugin in self.enabled() {
            let manifest = plugin.enabled().map(|m| m.servers.iter()).into_iter();
            let granted = &plugin.granted().process;
            let ran = manifest.flatten().filter(|s| granted.contains(&s.program));
            servers.extend(ran.map(|server| PluginServer {
                plugin: plugin.info.id.clone(),
                name: plugin.info.name.clone(),
                server: server.clone(),
            }));
        }
        servers
    }

    /// The languages in use: the plugins', then those that come with Hive (38.21b).
    pub fn languages(&self) -> &Languages {
        &self.languages
    }

    /// The commands of the plugins in use as the keymap names them, `<plugin>.<id>` (31.2d),
    /// by plugin, each in its manifest's order.
    pub fn commands(&self) -> Vec<String> {
        let mut ids = Vec::new();
        for plugin in &self.plugins {
            for command in plugin.enabled().into_iter().flat_map(|m| &m.commands) {
                ids.push(format!("{}.{}", plugin.info.id, command.id));
            }
        }
        ids
    }

    /// The plugin in use `plugin`'s command `command` (31.2d): its plugin's name and the
    /// command's label; `None` when no plugin in use has it.
    pub fn command(&self, plugin: &str, command: &str) -> Option<(&str, &str)> {
        let found = self.plugins.iter().find(|p| p.info.id == plugin)?;
        let command = found.enabled()?.commands.iter().find(|c| c.id == command)?;
        Some((&found.info.name, &command.label))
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

    /// The `plugin_grammars` message (31.2b).
    pub fn grammars(&self) -> Control {
        Control::PluginGrammars {
            grammars: self.grammars.clone(),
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
        languages: Vec::new(),
        commands: Vec::new(),
        views: Vec::new(),
        status: Vec::new(),
        layout: Vec::new(),
        events: manifest::Events::default(),
        settings: Vec::new(),
    }
}

/// A view of a manifest as the app is sent it (31.2h).
fn view_info(view: &manifest::View) -> PluginViewInfo {
    PluginViewInfo {
        id: view.id.clone(),
        label: view.label.clone(),
        icon: view.icon.clone(),
        place: match view.place {
            manifest::Place::Panel => ViewPlace::Panel,
            manifest::Place::Tab => ViewPlace::Tab,
        },
    }
}

/// A status item of a manifest as the app is sent it (31.2h).
fn status_info(status: &manifest::Status) -> PluginStatusInfo {
    PluginStatusInfo {
        id: status.id.clone(),
        side: match status.side {
            manifest::Side::Left => StatusSide::Left,
            manifest::Side::Right => StatusSide::Right,
        },
    }
}

/// The catalog in use and the last `plugins`, `plugin_problems`, `plugin_grammars` and `layout`
/// the apps were sent.
#[derive(Debug)]
pub struct Sent {
    catalog: Catalog,
    list: Control,
    problems: Control,
    grammars: Control,
    layout: Control,
}

/// No plugin, and no layout change of the user's.
impl Default for Sent {
    fn default() -> Self {
        Self::new(&LayoutSettings::default().0)
    }
}

impl Sent {
    /// No plugin yet, with the user's own `layout` (the settings' value as written).
    pub fn new(user: &Json) -> Self {
        let catalog = Catalog::default();
        Self {
            list: catalog.list(),
            problems: catalog.problems(),
            grammars: catalog.grammars(),
            layout: layout::resolve(&catalog, user),
            catalog,
        }
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// What a new app is sent: the list, the problems, the grammars, then the layout.
    pub fn messages(&self) -> [&Control; 4] {
        [&self.list, &self.problems, &self.grammars, &self.layout]
    }

    /// Takes `catalog` (read again) with the user's `layout`; the messages that differ from the
    /// ones last sent.
    pub fn update(&mut self, catalog: Catalog, user: &Json) -> Vec<Control> {
        let (list, problems) = (catalog.list(), catalog.problems());
        let grammars = catalog.grammars();
        let layout = layout::resolve(&catalog, user);
        self.catalog = catalog;
        let mut changed = Vec::new();
        let messages = [
            (&mut self.list, list),
            (&mut self.problems, problems),
            (&mut self.grammars, grammars),
            (&mut self.layout, layout),
        ];
        for (sent, now) in messages {
            if *sent != now {
                *sent = now.clone();
                changed.push(now);
            }
        }
        changed
    }

    /// The `layout` with the user's `layout` changed, when it differs from the one last sent.
    pub fn relayout(&mut self, user: &Json) -> Option<Control> {
        let now = layout::resolve(&self.catalog, user);
        (self.layout != now).then(|| {
            self.layout = now.clone();
            now
        })
    }
}

/// Longest `hive-plugins check` may take: it compiles the component, nothing more.
pub const CODE_CHECK_TIME: std::time::Duration = std::time::Duration::from_secs(60);
/// The most bytes of what `hive-plugins check` says that are read.
const CODE_CHECK_OUTPUT: u64 = 4096;

/// The WebAssembly part of the check (spike §7.1): `checker check <wasm>` (`hive-plugins`, which
/// compiles the component and runs nothing of it) says whether its imports are all of the
/// `hive:plugin` world (or WASI's) and its exports all there. `Err` is the problem, on one
/// line, `plugin.wasm: <why>`; a checker that cannot run, runs longer than [`CODE_CHECK_TIME`]
/// or grows past [`host::MEMORY_LIMIT`] (a plugin that large could never run) is one too.
pub fn check_code(checker: &Path, wasm: &Path) -> Result<(), String> {
    check_code_within(checker, wasm, &Watch::default())
}

/// How `hive-plugins check` is watched: the longest it may take, and the most memory of its
/// process group (its own), as `memory` reads it by the group's id.
struct Watch {
    time: std::time::Duration,
    memory: fn(u32) -> u64,
    most: u64,
}

/// [`CODE_CHECK_TIME`] and [`host::MEMORY_LIMIT`], the memory read of this machine.
impl Default for Watch {
    fn default() -> Self {
        Self {
            time: CODE_CHECK_TIME,
            memory: host::system_memory,
            most: host::MEMORY_LIMIT,
        }
    }
}

/// [`check_code`], watched by `watch`.
fn check_code_within(checker: &Path, wasm: &Path, watch: &Watch) -> Result<(), String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let problem = |why: &str| format!("{WASM}: {}", clip_line(why));
    // Nothing of the service's environment, nor its folder: the code is not trusted yet (31.2m;
    // and a coverage build's checker writes its data in its folder). So the path is absolute.
    let wasm = std::path::absolute(wasm).unwrap_or(wasm.to_path_buf());
    let mut command = Command::new(checker);
    command
        .arg("check")
        .arg(&wasm)
        .env_clear()
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    // A group of its own, so its memory is watched and it is ended whole.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = (command.spawn())
        .map_err(|e| problem(&format!("cannot be checked: {}: {e}", checker.display())))?;
    let stderr = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut said = Vec::new();
        let read = stderr.map(|pipe| pipe.take(CODE_CHECK_OUTPUT).read_to_end(&mut said));
        read.map(|_| said)
    });
    let poll = std::time::Duration::from_millis(20);
    let polls = watch.time.as_millis() / poll.as_millis();
    let mut status = None;
    let mut why = format!("checking it took longer than {:?}", watch.time);
    for _ in 0..=polls {
        status = child.try_wait().ok().flatten();
        if status.is_some() {
            break;
        }
        if (watch.memory)(child.id()) > watch.most {
            let most = watch.most >> 20;
            why = format!(
                "compiling it takes more than {most} MiB of memory, more than a plugin may use"
            );
            break;
        }
        std::thread::sleep(poll);
    }
    let Some(status) = status else {
        // Its group too, while it is not reaped yet: its id is still its own. Already gone if
        // it ended meanwhile; reaped either way.
        #[cfg(unix)]
        host::end_group(child.id());
        let _ = child.kill();
        let _ = child.wait();
        return Err(problem(&why));
    };
    let said = reader.join().ok().flatten().unwrap_or_default();
    let said = String::from_utf8_lossy(&said);
    match status.success() {
        true => Ok(()),
        false => Err(problem(said.trim())),
    }
}

/// The most characters kept of what the checker says.
const CODE_CHECK_CHARS: usize = 300;

/// `text` on one line, at most [`CODE_CHECK_CHARS`] characters.
fn clip_line(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(CODE_CHECK_CHARS) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line,
    }
}

/// What the install dialog says a permission does (spike §6), one line each.
pub fn describe(permissions: &Permissions) -> Vec<String> {
    kinds(permissions)
        .into_iter()
        .map(|(_, line)| line)
        .collect()
}

/// Each permission kind `permissions` holds, with the install dialog's words for it.
pub fn kinds(permissions: &Permissions) -> Vec<(PluginPermission, String)> {
    let mut lines = Vec::new();
    if permissions.files {
        let line = "Read files in your projects' worktrees".to_owned();
        lines.push((PluginPermission::Files, line));
    }
    if !permissions.network.is_empty() {
        let line = format!("Connect to {}", and(&permissions.network));
        lines.push((PluginPermission::Network, line));
    }
    if !permissions.process.is_empty() {
        lines.push((PluginPermission::Process, runs(&permissions.process)));
    }
    if permissions.agents {
        let line = "See your agents' states, titles and activity".to_owned();
        lines.push((PluginPermission::Agents, line));
    }
    if permissions.notify {
        lines.push((PluginPermission::Notify, "Show notifications".to_owned()));
    }
    lines
}

/// Each kind `asked` holds, in words, with how much of it `granted` holds (Settings' switches).
pub fn asks(asked: &Permissions, granted: &Permissions) -> Vec<PluginAsk> {
    let share = |asked: &[String], granted: &[String]| match granted.len() {
        0 => Granted::Nothing,
        n if n >= asked.len() => Granted::Whole,
        _ => Granted::Part,
    };
    let flag = |on: bool| if on { Granted::Whole } else { Granted::Nothing };
    let lines = kinds(asked).into_iter();
    lines
        .map(|(permission, text)| {
            let granted = match permission {
                PluginPermission::Files => flag(granted.files),
                PluginPermission::Network => share(&asked.network, &granted.network),
                PluginPermission::Process => share(&asked.process, &granted.process),
                PluginPermission::Agents => flag(granted.agents),
                PluginPermission::Notify => flag(granted.notify),
            };
            PluginAsk {
                permission,
                text,
                granted,
            }
        })
        .collect()
}

/// The programs whose work is to run other programs or code (32.7's Q14, R32.5.7): shells,
/// interpreters, launchers, editors, package, environment and build tools, containers and
/// clusters. Each by its name in lower case, without a Windows extension or a version
/// (`Python3.12.EXE` is `python`). Not exhaustive: every grant already says the plugin can do
/// whatever the program can.
const RUNS_ANYTHING: &str = "\
     ansible ansible-playbook ant arch asdf ash awk bash bazel brew bun bundle bunx busybox \
     caffeinate cargo cmake cmd composer conda corepack csh dash deno direnv doas docker \
     docker-compose dotnet emacs env find fish gawk gem go gradle gradlew hatch helm java julia \
     just ksh kubectl launchctl lua luajit make mise mix mvn nice ninja nix nix-shell node \
     nodejs nohup npm npx nu nvim open osascript pdm perl php pip pipenv pipx pnpm pnpx podman \
     poetry powershell pwsh python pythonw rake rscript ruby sbt screen script sh ssh sudo \
     swift tclsh tcsh terraform timeout tmux tox uv uvx vagrant vim wsl xargs xcrun yarn zsh";

/// The Windows extensions a program's name may end with, stripped before it is looked up.
const EXTENSIONS: [&str; 4] = [".exe", ".cmd", ".bat", ".ps1"];

/// Whether `program` runs other programs or code by its work ([`RUNS_ANYTHING`]).
fn runs_anything(program: &str) -> bool {
    let name = program.to_ascii_lowercase();
    let bare = (EXTENSIONS.iter())
        .find_map(|extension| name.strip_suffix(extension))
        .unwrap_or(&name);
    let unversioned = bare.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    RUNS_ANYTHING
        .split_whitespace()
        .any(|known| known == unversioned)
}

/// The install dialog's words for a `process` grant of `programs` (32.7's Q14): the plugin
/// gives the arguments, so it can do whatever they can (`git -c alias.x='!sh …'` runs any
/// command); a shell, an interpreter or a build tool runs anything, which is said more
/// strongly, naming it.
fn runs(programs: &[String]) -> String {
    let all = and(programs);
    let anything: Vec<String> = (programs.iter())
        .filter(|program| runs_anything(program))
        .cloned()
        .collect();
    let warning = match (anything.as_slice(), programs.len()) {
        ([], 1) => {
            format!("the plugin can do whatever {all} can, including running other commands")
        }
        ([], _) => "the plugin can do whatever they can, including running other commands".into(),
        ([one], _) => format!("{one} runs any program or code it is given"),
        (many, n) if many.len() == n => "they run any program or code they are given".into(),
        (many, _) => format!("{} run any program or code they are given", and(many)),
    };
    match anything.is_empty() {
        true => format!("Run {all} with any arguments: {warning}"),
        false => {
            format!(
                "Run {all} with any arguments: {warning}, so the plugin can do anything you can"
            )
        }
    }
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
pub fn adds(manifest: &Manifest, code: bool) -> String {
    let counted = [
        (manifest.grammars.len(), "grammar"),
        (manifest.themes.len(), "theme"),
        (manifest.servers.len(), "language server"),
        (manifest.languages.len(), "language"),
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
///
/// The component itself is checked by `checker` (`hive-plugins`, [`check_code`]) once the
/// folder has no other problem; without a `checker` there, a note says it was not.
pub fn check_command(
    folder: &Path,
    installed: &Path,
    checker: &Path,
    out: &mut dyn Write,
) -> io::Result<bool> {
    check_as(folder, Origin::Outside, (installed, checker), out)
}

/// `hive plugin check --listed <path>` (39.12f), for the repository of Hive's list: `path` as the
/// list takes it. A folder is a plugin that may say what only a listed one may; a file is the list
/// itself, not signed yet, read as Hive reads it, each plugin with what it adds and asks.
pub fn check_listed(
    path: &Path,
    installed: &Path,
    checker: &Path,
    out: &mut dyn Write,
) -> io::Result<bool> {
    if path.is_dir() {
        return check_as(path, Origin::Listed, (installed, checker), out);
    }
    let list = read(path, listed::LIMIT as u64).map_err(|e| e.to_string());
    let list = list.and_then(|body| listed::List::unsigned(&body).map_err(|e| e.to_string()));
    let (mut lines, mut problems) = (Vec::new(), Vec::new());
    match &list {
        Ok(list) => {
            for entry in list.entries() {
                match &entry.manifest {
                    Ok(manifest) => lines.append(&mut says(manifest, false)),
                    Err(why) => problems.push(format!("{}: {why}", entry.id)),
                }
            }
        }
        Err(why) => problems.push(why.clone()),
    }
    conclude(lines, &problems, out)
}

/// What a check says of a plugin: its name, what it adds and what it asks for.
fn says(manifest: &Manifest, code: bool) -> Vec<String> {
    let (id, version, name) = (&manifest.id, &manifest.version, &manifest.name);
    let mut lines = vec![
        format!("{id} {version}: {name}"),
        format!("adds: {}", adds(manifest, code)),
    ];
    let asks = describe(&manifest.permissions).into_iter();
    lines.extend(asks.map(|line| format!("asks: {line}")));
    lines
}

/// [`check_command`] of a folder from `origin`.
fn check_as(
    folder: &Path,
    origin: Origin,
    (installed, checker): (&Path, &Path),
    out: &mut dyn Write,
) -> io::Result<bool> {
    let checked = check_from(folder, origin);
    let mut problems = checked.problems.clone();
    // Where `hive-plugins` is not installed (an author's CI without Hive's app), the code is
    // not checked, and that is said, not counted as a problem.
    let mut notes = Vec::new();
    if checked.code && checked.usable() {
        match checker.is_file() {
            true => problems.extend(check_code(checker, &folder.join(WASM)).err()),
            false => notes.push(format!(
                "note: {WASM} not checked: hive-plugins is not installed here"
            )),
        }
    }
    let place = crate::paths::canonical(folder).unwrap_or_else(|_| folder.to_owned());
    let source = PluginSource::Folder {
        path: place.to_string_lossy().into_owned(),
    };
    let mut lines = Vec::new();
    if let Some(manifest) = &checked.manifest {
        let (installed, _) = Installed::load(installed);
        problems.extend(installed.taken(&manifest.id, &source));
        lines.append(&mut says(manifest, checked.code));
    }
    lines.append(&mut notes);
    conclude(lines, &problems, out)
}

/// Writes a check's `lines`, its `problems` and how many there are; `false` when there is one.
fn conclude(mut lines: Vec<String>, problems: &[String], out: &mut dyn Write) -> io::Result<bool> {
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

/// `hive plugin dev <folder>` (31.2i): writes what the service's `answer` says to `out`, as
/// `hive plugin check` does, and whether the plugin waits for the user's confirmation in Hive.
pub fn dev_report(answer: &Control, out: &mut dyn Write) -> io::Result<bool> {
    let mut lines = Vec::new();
    let waiting = match answer {
        Control::PluginReview { review } => {
            let (id, version, name) = (&review.id, &review.version, &review.name);
            lines.push(format!("{id} {version}: {name}"));
            lines.push(format!("adds: {}", review.adds));
            lines.extend(review.asks.iter().map(|line| format!("asks: {line}")));
            let problems = review.problems.iter();
            lines.extend(problems.map(|line| format!("problem: {line}")));
            let waiting = review.problems.is_empty();
            lines.push(match review.problems.len() {
                0 => "Confirm it in Hive: it is loaded from this folder and read again when its files change.".to_owned(),
                1 => "1 problem".to_owned(),
                n => format!("{n} problems"),
            });
            waiting
        }
        Control::PluginFailed { message } => {
            lines.push(format!("hive: {message}"));
            false
        }
        _ => {
            lines.push("hive: unexpected answer from the Hive service".to_owned());
            false
        }
    };
    for line in lines {
        let line: String = line
            .chars()
            .map(|c| if crate::adapter::invisible(c) { ' ' } else { c })
            .collect();
        writeln!(out, "{line}")?;
    }
    Ok(waiting)
}

#[cfg(test)]
mod tests;

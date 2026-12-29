//! Themes from a file (30.5b, `docs/spike/themes.md`, approved 2026-11-27): the built-ins
//! One Dark and One Light, compiled in, and `~/.hive/themes/<id>.json`, read like the settings
//! file (size-limited, typed, never trusted). A theme sets only what it changes on top of its
//! parent (`extends`, or the built-in of its `appearance`), so every theme is complete.
//!
//! Two levels of failure (§5.2): a file that cannot be used (unreadable, too large, not JSON, a
//! bad `appearance` or `extends`, a missing parent, a cycle, too deep) shows the built-in of its
//! appearance with the reason; a bad value is ignored, its parent's kept, with a problem. Unknown
//! keys are hints. Every value is written again from its checked form, and only through the fixed
//! table of [`keys`], so a file cannot put anything else into the app's CSS. Contrast under WCAG
//! AA gives warnings, never a refusal ([`crate::contrast`]).
//!
//! Making the folder, watching it and writing a new theme: [`folder`] (30.5c).
//!
//! Plugins' themes (31.2c, `docs/spike/plugins.md` §5.2): an enabled, usable plugin's
//! `themes/<name>.json` is the theme `<plugin>.<name>`, read and resolved as a user's file is.
//! A file of the user's with the same id wins (as the user's own servers and layout do): the
//! plugin's is left out with a problem. A plugin theme's id fits [`NAME_LIMIT`] (the plugin's
//! check).

pub mod folder;
mod keys;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::{fs, io};

use hive_protocol::theme::{
    Appearance, ContrastWarning, HIVE_DARK, HIVE_LIGHT, ONE_DARK, ONE_LIGHT, ResolvedTheme, SYSTEM,
    Shown, ThemeInfo, ThemePlugin, ThemeTerminal,
};
use hive_protocol::{AppearanceSettings, Control};
use serde_json::Value as Json;

use crate::changes::open_nonblocking;
use crate::contrast::{self, Rgb};
use crate::git::read_limited;
use keys::{Key, Kind, Out};

/// The most bytes a theme file may have.
pub const FILE_LIMIT: u64 = 64 * 1024;
/// The most theme files read from the folder, the first by id; and the most plugins' themes.
pub const THEME_LIMIT: usize = 64;
/// The most themes in an `extends` chain, the built-in at its root not counted.
pub const DEPTH_LIMIT: usize = 8;
/// The most characters of a theme's name and of an id.
pub const NAME_LIMIT: usize = 64;
/// The most bytes of a font family list.
pub const FAMILY_LIMIT: usize = 256;
/// The most characters of a file quoted in a problem or a hint.
pub const QUOTE_LIMIT: usize = 80;
/// The most problems, and the most hints, kept of one file; and the most file names of the
/// folder listed as not ids.
pub const NOTE_LIMIT: usize = 32;
/// The most ids kept while the folder is listed: those read, then enough of the ignored ones to
/// fill their (clipped) problem; the rest are dropped, so no folder fills the memory.
/// [`THEME_LIMIT`] + [`NOTE_LIMIT`], written out: a mutated sum would keep more unseen.
const KEPT_IDS: usize = 96;

/// The built-ins (#23), the roots of every chain. One Dark and One Light come first, at their
/// appearance's index: they are what a theme with no `extends` is on top of, and what a theme
/// that cannot be used falls back to. Hive Dark and Hive Light (33.20) set every key themselves.
const BUILTINS: [(&str, &str); 4] = [
    (ONE_DARK, include_str!("../themes/one-dark.json")),
    (ONE_LIGHT, include_str!("../themes/one-light.json")),
    (HIVE_DARK, include_str!("../themes/hive-dark.json")),
    (HIVE_LIGHT, include_str!("../themes/hive-light.json")),
];

/// The hint of a theme that is not on Hive Dark or Hive Light (33.20, the human's Q8 of
/// `docs/review/design/identity.md` §7: a hint, never a refusal). Shown under the theme select.
const IDENTITY_HINT: &str = "Hive's own colors (neutral states, amber when an agent \
    needs you, red when one fails) come with Hive Dark and Hive Light; this theme shows the \
    states in its own colors.";

/// Whether the built-in `id` is Hive Dark or Hive Light, the identity's own pair.
fn is_hive(id: &str) -> bool {
    matches!(id, HIVE_DARK | HIVE_LIGHT)
}

/// A checked value.
#[derive(Debug, Clone, PartialEq)]
enum Value {
    /// The colour and its alpha, 255 when opaque.
    Color(Rgb, u8),
    /// Pixels, in tenths.
    Tenths(i64),
    /// The terminal's line height, in hundredths.
    Hundredths(i64),
    /// A font family list as written back.
    Family(String),
    Flag(bool),
}

static UNSET_FLAG: Value = Value::Flag(false);

/// One file as read: its own keys, not yet on top of its parent's.
#[derive(Debug, Clone, Default)]
struct Layer {
    id: String,
    file: String,
    name: Option<String>,
    appearance: Option<Appearance>,
    extends: Option<String>,
    values: BTreeMap<&'static str, Value>,
    problems: Vec<String>,
    hints: Vec<String>,
}

/// A file that cannot be used, with what is known of it.
#[derive(Debug, Clone)]
struct Unusable {
    name: Option<String>,
    appearance: Option<Appearance>,
    reason: String,
}

/// Every theme: the built-ins, the folder's files and the plugins', each parsed once.
#[derive(Debug, Clone)]
pub struct Catalog {
    builtins: [Layer; BUILTINS.len()],
    files: BTreeMap<String, Result<Layer, Unusable>>,
    /// The plugins' themes, by id, with their plugin.
    owners: BTreeMap<String, ThemePlugin>,
    /// The id of every plugin read, in use or not: `<plugin>.<name>` names a plugin's theme.
    known: BTreeSet<String>,
    problems: Vec<String>,
}

/// What the plugins bring to the themes (31.2c): the themes of those in use, and the id of
/// every plugin read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plugins {
    pub themes: Vec<PluginThemes>,
    pub known: Vec<String>,
}

/// The themes of a plugin in use (31.2c): read from its folder `dir` as `<id>.<name>`.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginThemes {
    /// The plugin's id.
    pub id: String,
    /// The plugin's name, which Settings lists its themes under.
    pub name: String,
    pub dir: PathBuf,
    /// Its manifest's `themes`: `themes/<name>.json`.
    pub files: Vec<String>,
}

/// The built-ins alone; the disk is not touched.
impl Default for Catalog {
    fn default() -> Self {
        Self {
            builtins: BUILTINS.map(|(id, text)| {
                parse(id, &format!("{id}.json"), text.as_bytes()).unwrap_or_default()
            }),
            files: BTreeMap::new(),
            owners: BTreeMap::new(),
            known: BTreeSet::new(),
            problems: Vec::new(),
        }
    }
}

impl Catalog {
    /// The built-ins and the themes of `dir` (`~/.hive/themes`); a missing folder has none.
    /// Only `*.json` files are themes; hidden files are skipped.
    pub fn read(dir: &Path) -> Self {
        Self::read_with(dir, &Plugins::default())
    }

    /// [`Catalog::read`], and the themes of the plugins in use, `plugins`: the first
    /// [`THEME_LIMIT`] of them in order, each but one whose id a file of the user's has.
    pub fn read_with(dir: &Path, plugins: &Plugins) -> Self {
        let mut problems = Vec::new();
        let entries = match fs::read_dir(dir) {
            Ok(entries) => Some(entries),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => {
                problems.push(format!("Cannot read {}: {e}", dir.display()));
                None
            }
        };
        let (mut ids, mut bad, mut more_bad) = (BTreeSet::new(), BTreeSet::new(), 0);
        let mut shadowed = [false; BUILTINS.len()];
        for entry in entries.into_iter().flatten().filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(id) = name
                .strip_suffix(".json")
                .filter(|_| !name.starts_with('.'))
            else {
                continue;
            };
            if !is_id(id) {
                more_bad += keep(&mut bad, name, NOTE_LIMIT);
            } else if let Some(index) = builtin(id) {
                shadowed[index] = true;
            } else {
                keep(&mut ids, id.to_owned(), KEPT_IDS);
            }
        }
        for name in &bad {
            problems.push(format!(
                "{}: a theme's file name is lower case letters, digits, '.', '_' and '-'",
                clip(name)
            ));
        }
        if more_bad > 0 {
            problems.push(format!("… and {more_bad} more"));
        }
        for ((id, _), _) in BUILTINS.iter().zip(shadowed).filter(|(_, named)| *named) {
            problems.push(format!(
                "{id} is a built-in theme: name yours otherwise and set \"extends\": \"{id}\""
            ));
        }
        let mut ids: Vec<String> = ids.into_iter().collect();
        if ids.len() > THEME_LIMIT {
            let ignored = ids.split_off(THEME_LIMIT).join(", ");
            problems.push(format!(
                "Only {THEME_LIMIT} themes are read: {} ignored",
                clip(&ignored)
            ));
        }
        let mut files: BTreeMap<_, _> = ids
            .into_iter()
            .map(|id| {
                let file = format!("{id}.json");
                let read = read_file(&dir.join(&file), &file);
                let theme = read.and_then(|bytes| parse(&id, &file, &bytes));
                (id, theme)
            })
            .collect();
        let yours: BTreeSet<String> = files.keys().cloned().collect();
        let mut owners = BTreeMap::new();
        let mut ignored = Vec::new();
        for plugin in &plugins.themes {
            for file in &plugin.files {
                let Some(id) = crate::plugins::theme_of(&plugin.id, file) else {
                    continue;
                };
                // Yours wins (spike §5.2 left it open; the user's own servers and layout win).
                if yours.contains(&id) {
                    problems.push(format!(
                        "{id}: your {id}.json is shown, not {}'s {file}",
                        plugin.id
                    ));
                    continue;
                }
                if owners.len() == THEME_LIMIT {
                    ignored.push(id);
                    continue;
                }
                let shown = format!("{}/{file}", plugin.id);
                let read = read_file(&plugin.dir.join(file), &shown);
                let theme = read.and_then(|bytes| parse(&id, &shown, &bytes));
                // As the plugin's check: never on top of another plugin's theme (a file of
                // yours, whatever its id, may be extended).
                let theme = theme.and_then(|layer| {
                    let parent = layer.extends.as_deref().filter(|p| !yours.contains(*p));
                    let bad = parent.and_then(|parent| {
                        crate::plugins::extends(&plugin.id, &plugin.files, &shown, parent)
                    });
                    match bad {
                        None => Ok(layer),
                        Some(reason) => Err(Unusable {
                            name: layer.name,
                            appearance: layer.appearance,
                            reason,
                        }),
                    }
                });
                files.insert(id.clone(), theme);
                let owner = ThemePlugin {
                    id: plugin.id.clone(),
                    name: plugin.name.clone(),
                };
                owners.insert(id, owner);
            }
        }
        if !ignored.is_empty() {
            problems.push(format!(
                "Only {THEME_LIMIT} plugins' themes are read: {} ignored",
                clip(&ignored.join(", "))
            ));
        }
        Self {
            files,
            owners,
            known: plugins.known.iter().cloned().collect(),
            problems,
            ..Self::default()
        }
    }

    /// Whether `id` names a theme: a built-in or a file, usable or not.
    pub fn has(&self, id: &str) -> bool {
        builtin(id).is_some() || self.files.contains_key(id)
    }

    /// The plugin whose theme `id` is, when it is a plugin's.
    pub fn plugin(&self, id: &str) -> Option<&ThemePlugin> {
        self.owners.get(id)
    }

    /// Whether `id`, which is no theme, names a plugin's (`<plugin>.<name>` of a plugin read).
    pub fn plugins_name(&self, id: &str) -> bool {
        let plugin = id.split_once('.').map(|(plugin, _)| plugin);
        plugin.is_some_and(|plugin| self.known.contains(plugin))
    }

    /// Why there is no theme `id`: no plugin in use has it (a plugin's id), or no file of the
    /// folder.
    pub fn nowhere(&self, id: &str) -> String {
        if self.plugins_name(id) {
            format!("no plugin in use has the theme {}", clip(id))
        } else {
            format!("there is no {}.json in ~/.hive/themes", clip(id))
        }
    }

    /// The `themes` message: the built-ins, then the files by id, then the plugins' themes by
    /// id, and the folder's problems.
    pub fn list(&self) -> Control {
        let ids = BUILTINS.iter().map(|(id, _)| *id);
        let files = self.files.keys().map(String::as_str);
        let (theirs, yours): (Vec<&str>, Vec<&str>) =
            files.partition(|id| self.owners.contains_key(*id));
        let themes = ids
            .chain(yours)
            .chain(theirs)
            .map(|id| {
                let theme = self.resolve(id, Appearance::Dark);
                ThemeInfo {
                    id: id.to_owned(),
                    name: theme.name,
                    appearance: theme.appearance,
                    builtin: builtin(id).is_some(),
                    problems: theme.problems.len() as u32,
                    plugin: self.plugin(id).cloned(),
                }
            })
            .collect();
        Control::Themes {
            themes,
            problems: self.problems.clone(),
        }
    }

    /// The `theme` message for the settings: the named theme in the slot of its appearance, or
    /// with `system` the dark and light ones.
    pub fn message(&self, settings: &AppearanceSettings) -> Control {
        if settings.theme == SYSTEM {
            return Control::Theme {
                shown: Shown::System,
                dark: Some(Box::new(
                    self.resolve(&settings.dark_theme, Appearance::Dark),
                )),
                light: Some(Box::new(
                    self.resolve(&settings.light_theme, Appearance::Light),
                )),
            };
        }
        let theme = Box::new(self.resolve(&settings.theme, Appearance::Dark));
        match theme.appearance {
            Appearance::Dark => Control::Theme {
                shown: Shown::Dark,
                dark: Some(theme),
                light: None,
            },
            Appearance::Light => Control::Theme {
                shown: Shown::Light,
                dark: None,
                light: Some(theme),
            },
        }
    }

    /// The theme `id` ready to apply. One that cannot be used (or is not there) is the built-in
    /// of its appearance (`unknown` when that is not known either), with the reason.
    pub fn resolve(&self, id: &str, unknown: Appearance) -> ResolvedTheme {
        match self.chain(id) {
            Ok((layers, root)) => self.apply(id, &layers, root),
            Err(failed) => {
                let appearance = failed.appearance.unwrap_or(unknown);
                let root = &self.builtins[appearance as usize];
                let mut theme = self.apply(root.id.as_str(), &[], appearance as usize);
                let name = failed.name.unwrap_or_else(|| clip(id));
                theme.problems = vec![format!(
                    "{name} cannot be used: {}. Showing {}.",
                    failed.reason, theme.name
                )];
                theme.id = clip(id);
                theme.name = name;
                theme.fallback = true;
                theme
            }
        }
    }

    /// The files from `id` up to the built-in at the root (its index), child first.
    fn chain(&self, id: &str) -> Result<(Vec<&Layer>, usize), Unusable> {
        let mut layers: Vec<&Layer> = Vec::new();
        let mut at = id.to_owned();
        loop {
            if let Some(root) = builtin(&at) {
                return Ok((layers, root));
            }
            let child = layers.last().map(|layer| layer.file.as_str());
            let fail = |reason: String| Unusable {
                name: layers.first().and_then(|layer| layer.name.clone()),
                appearance: layers.iter().find_map(|layer| layer.appearance),
                reason,
            };
            let layer = match (self.files.get(&at), child) {
                (None, None) => return Err(fail(self.nowhere(&at))),
                (None, Some(child)) => {
                    return Err(fail(format!("{child}: extends {at}, which is not a theme")));
                }
                (Some(Err(unusable)), None) => return Err(unusable.clone()),
                (Some(Err(unusable)), Some(child)) => {
                    let mut failed = fail(format!("{child}: extends {at}, which cannot be used"));
                    failed.appearance = failed.appearance.or(unusable.appearance);
                    return Err(failed);
                }
                (Some(Ok(layer)), _) => layer,
            };
            if layers.iter().any(|seen| seen.id == layer.id) {
                let mut ids: Vec<&str> = layers.iter().map(|seen| seen.id.as_str()).collect();
                ids.push(&layer.id);
                return Err(fail(format!("\"extends\" goes round: {}", ids.join(" → "))));
            }
            if layers.len() == DEPTH_LIMIT {
                return Err(fail(format!(
                    "more than {DEPTH_LIMIT} themes extend each other"
                )));
            }
            layers.push(layer);
            at = layer.parent().to_owned();
        }
    }

    /// `layers` (child first) on top of the built-in `root`, written out.
    fn apply(&self, id: &str, layers: &[&Layer], root: usize) -> ResolvedTheme {
        let base = &self.builtins[root];
        let mut values = base.values.clone();
        for layer in layers.iter().rev() {
            values.extend(layer.values.iter().map(|(k, v)| (*k, v.clone())));
        }
        let all = || layers.iter().copied().chain([base]);
        let (vars, colorblind_vars, terminal) = output(&values);
        ResolvedTheme {
            id: id.to_owned(),
            name: match layers.first() {
                Some(layer) => layer.name.clone().unwrap_or_else(|| layer.id.clone()),
                None => base.name.clone().unwrap_or_default(),
            },
            appearance: all().find_map(|layer| layer.appearance).unwrap_or_default(),
            vars,
            colorblind_vars,
            terminal,
            fallback: false,
            problems: all().flat_map(|layer| layer.problems.clone()).collect(),
            hints: all()
                .flat_map(|layer| layer.hints.clone())
                .chain((!is_hive(&base.id)).then(|| IDENTITY_HINT.to_owned()))
                .collect(),
            warnings: warnings(&values, &base.id, &base.values),
        }
    }
}

impl Layer {
    /// The theme this one is on top of.
    fn parent(&self) -> &str {
        match (&self.extends, self.appearance) {
            (Some(parent), _) => parent,
            (None, Some(Appearance::Light)) => ONE_LIGHT,
            (None, _) => ONE_DARK,
        }
    }

    fn problem(&mut self, line: String) {
        if self.problems.len() < NOTE_LIMIT {
            self.problems.push(line);
        }
    }

    fn hint(&mut self, line: String) {
        if self.hints.len() < NOTE_LIMIT {
            self.hints.push(line);
        }
    }

    /// The keys under `path`: a value is checked, a section walked, anything else a hint.
    fn walk(&mut self, path: String, value: &Json) {
        let style = path.starts_with("syntax.") && value.is_object();
        if let Some(key) = keys::find(&path).filter(|_| !style) {
            return self.set(key, value);
        }
        if let Some(key) = path
            .strip_suffix(".color")
            .filter(|base| base.starts_with("syntax."))
            .and_then(keys::find)
        {
            return self.set(key, value);
        }
        match value {
            Json::Object(map) if keys::is_section(&path) => {
                for (name, value) in map {
                    self.walk(format!("{path}.{name}"), value);
                }
            }
            _ if keys::is_section(&path) => {
                let line = format!("{}: {path} must be an object", self.file);
                self.problem(line);
            }
            _ => {
                let line = format!("{}: {} is not a theme key", self.file, clip(&path));
                self.hint(line);
            }
        }
    }

    /// Checks `value` for `key`: kept, or a problem and the parent's value stays.
    fn set(&mut self, key: &'static Key, value: &Json) {
        match check(key.kind, value) {
            Some(checked) => {
                self.values.insert(key.path, checked);
            }
            None => {
                let line = format!(
                    "{}: {} must be {} (got {})",
                    self.file,
                    key.path,
                    expected(key.kind),
                    clip(&value.to_string())
                );
                self.problem(line);
            }
        }
    }
}

/// The built-in `id`'s index in [`BUILTINS`], if it is one.
fn builtin(id: &str) -> Option<usize> {
    BUILTINS.iter().position(|(builtin, _)| *builtin == id)
}

/// A theme's id, the file name without `.json`, and as the settings and `extends` name it:
/// `^[a-z0-9][a-z0-9._-]{0,63}$` (a plugin's is `<plugin>.<name>`).
pub fn is_id(id: &str) -> bool {
    let first = id.bytes().next();
    first.is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && id.len() <= NAME_LIMIT
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
}

/// Adds `item` to `kept`, which holds the first `limit` in order: 1 when one falls out.
fn keep(kept: &mut BTreeSet<String>, item: String, limit: usize) -> usize {
    kept.insert(item);
    usize::from(kept.len() > limit && kept.pop_last().is_some())
}

/// `text`, cut at [`QUOTE_LIMIT`] characters with `…`.
fn clip(text: &str) -> String {
    match text.char_indices().nth(QUOTE_LIMIT) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

/// A theme file's bytes, the file named `file` in a reason: a regular file (a link is never
/// followed) of at most [`FILE_LIMIT`].
fn read_file(path: &Path, file: &str) -> Result<Vec<u8>, Unusable> {
    let fail = |why: String| Unusable {
        name: None,
        appearance: None,
        reason: format!("{file}: {why}"),
    };
    let meta = fs::symlink_metadata(path).map_err(|e| fail(e.to_string()))?;
    if !meta.file_type().is_file() {
        return Err(fail("not a regular file (links are not followed)".into()));
    }
    let mut opened = open(path).map_err(|e| fail(e.to_string()))?;
    read_limited(&mut opened, FILE_LIMIT).map_err(|e| fail(e.to_string()))
}

/// `path` opened for reading only while it is still a regular file: a link or a FIFO swapped in
/// after the check is neither followed nor waited on ([`open_nonblocking`]), and refused.
fn open(path: &Path) -> io::Result<fs::File> {
    let file = open_nonblocking(path)?;
    if file.metadata()?.is_file() {
        Ok(file)
    } else {
        Err(io::Error::other("not a regular file"))
    }
}

/// The theme `id` from the `bytes` of its file, named `file` in each line.
fn parse(id: &str, file: &str, bytes: &[u8]) -> Result<Layer, Unusable> {
    let file = file.to_owned();
    let unusable = |name: Option<String>, appearance, reason: String| Unusable {
        name,
        appearance,
        reason: format!("{file}{reason}"),
    };
    let json: Json = serde_json::from_slice(bytes).map_err(|e| {
        let text = e.to_string();
        let what = text
            .rsplit_once(" at line ")
            .map_or(text.as_str(), |(w, _)| w);
        let at = format!(" line {}, column {}: {what}", e.line(), e.column());
        unusable(None, None, at)
    })?;
    let Json::Object(top) = json else {
        return Err(unusable(None, None, ": a theme is a JSON object".into()));
    };
    let mut layer = Layer {
        id: id.to_owned(),
        file: file.clone(),
        ..Layer::default()
    };
    if let Some(value) = top.get("name") {
        layer.name = name(value);
        if layer.name.is_none() {
            layer.problem(format!(
                "{file}: name must be 1 to {NAME_LIMIT} characters, without control characters (got {})",
                clip(&value.to_string())
            ));
        }
    }
    layer.appearance = match top.get("appearance") {
        None => None,
        Some(value) => Some(match value.as_str() {
            Some("dark") => Appearance::Dark,
            Some("light") => Appearance::Light,
            _ => {
                let got = clip(&value.to_string());
                let why = format!(": appearance must be \"dark\" or \"light\" (got {got})");
                return Err(unusable(layer.name, None, why));
            }
        }),
    };
    layer.extends = match top.get("extends") {
        None => None,
        Some(Json::String(parent)) if is_id(parent) => Some(parent.clone()),
        Some(value) => {
            let got = clip(&value.to_string());
            let why = format!(": extends must be a theme's id (got {got})");
            return Err(unusable(layer.name, layer.appearance, why));
        }
    };
    if layer.appearance.is_none() && layer.extends.is_none() {
        let why = ": a theme without \"extends\" needs \"appearance\": \"dark\" or \"light\"";
        return Err(unusable(layer.name, None, why.into()));
    }
    for (key, value) in &top {
        if !matches!(key.as_str(), "name" | "appearance" | "extends" | "$schema") {
            layer.walk(key.clone(), value);
        }
    }
    Ok(layer)
}

/// The errors of the theme file `file` (named so in each line, e.g. a plugin's
/// `themes/dusk.json`, 31.2a) read alone from its `bytes`: why it cannot be used, or each value
/// ignored; and the theme it extends, when it says. Hints and contrast warnings are not errors;
/// whether its parent exists is known only with the other themes.
pub fn errors(file: &str, bytes: &[u8]) -> (Vec<String>, Option<String>) {
    let id = file.strip_suffix(".json").unwrap_or(file);
    match parse(id, file, bytes) {
        Ok(layer) => (layer.problems, layer.extends),
        Err(unusable) => (vec![unusable.reason], None),
    }
}

/// A theme's name: trimmed, 1 to [`NAME_LIMIT`] characters, no control characters.
fn name(value: &Json) -> Option<String> {
    let name = value.as_str()?.trim();
    let count = name.chars().count();
    ((1..=NAME_LIMIT).contains(&count) && !name.chars().any(char::is_control))
        .then(|| name.to_owned())
}

/// `value` checked as a `kind`.
fn check(kind: Kind, value: &Json) -> Option<Value> {
    match kind {
        Kind::Color => color(value.as_str()?),
        Kind::Opaque => color(value.as_str()?).filter(|c| matches!(c, Value::Color(_, 255))),
        Kind::Px { min, max } => {
            let tenths = decimals(value.as_f64()?, 10)?;
            (min * 10..=max * 10)
                .contains(&tenths)
                .then_some(Value::Tenths(tenths))
        }
        Kind::LineHeight => {
            let hundredths = decimals(value.as_f64()?, 100)?;
            (100..=200)
                .contains(&hundredths)
                .then_some(Value::Hundredths(hundredths))
        }
        Kind::Family => family(value.as_str()?).map(Value::Family),
        Kind::Flag(_) => value.as_bool().map(Value::Flag),
    }
}

/// What a `kind` must be, for a problem.
fn expected(kind: Kind) -> String {
    match kind {
        Kind::Color => "a color like #rrggbb".into(),
        Kind::Opaque => "an opaque color like #rrggbb".into(),
        Kind::Px { min, max } => {
            format!("a number from {min} to {max}, whole or with one decimal")
        }
        Kind::LineHeight => "a number from 1 to 2, with at most two decimals".into(),
        Kind::Family => format!(
            "font families separated by commas, each a plain name or quoted, at most {FAMILY_LIMIT} bytes"
        ),
        Kind::Flag(_) => "true or false".into(),
    }
}

/// `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`, any case.
fn color(text: &str) -> Option<Value> {
    let digits = text
        .strip_prefix('#')
        .filter(|d| matches!(d.len(), 3 | 4 | 6 | 8) && d.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let full: String = if digits.len() <= 4 {
        digits.chars().flat_map(|d| [d, d]).collect()
    } else {
        digits.to_owned()
    };
    let byte = |i: usize| {
        full.get(i..i + 2)
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
    };
    Some(Value::Color(
        [byte(0)?, byte(2)?, byte(4)?],
        byte(6).unwrap_or(255),
    ))
}

/// `number` in `scale`ths when it has no finer part: the whole number divided back gives it.
fn decimals(number: f64, scale: i64) -> Option<i64> {
    let whole = (number * scale as f64).round();
    (whole / scale as f64 == number && whole.abs() < 1e9).then_some(whole as i64)
}

/// A CSS font family list written again: each name bare (letters, digits, spaces, `-`) or
/// double-quoted (no quotes, backslashes, `;{}<>` or control characters inside).
fn family(text: &str) -> Option<String> {
    if text.len() > FAMILY_LIMIT {
        return None;
    }
    let names: Option<Vec<String>> = text
        .split(',')
        .map(|name| {
            let name = name.trim();
            let quoted = ['"', '\'']
                .iter()
                .find_map(|q| name.strip_prefix(*q)?.strip_suffix(*q));
            match quoted {
                Some(inner) => (!inner.trim().is_empty()
                    && !inner
                        .chars()
                        .any(|c| c.is_control() || "\"'\\;{}<>".contains(c)))
                .then(|| format!("\"{inner}\"")),
                None => (!name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_alphanumeric() || c == ' ' || c == '-'))
                .then(|| name.to_owned()),
            }
        })
        .collect();
    Some(names?.join(", "))
}

/// `value` as the CSS (or xterm) text of a `kind`.
fn text(kind: Kind, value: &Value) -> String {
    match (kind, value) {
        (_, Value::Color(rgb, 255)) => contrast::to_hex(*rgb),
        (_, Value::Color(rgb, alpha)) => format!("{}{alpha:02x}", contrast::to_hex(*rgb)),
        (_, Value::Tenths(t)) if t % 10 == 0 => format!("{}px", t / 10),
        (_, Value::Tenths(t)) => format!("{}.{}px", t / 10, t % 10),
        (_, Value::Hundredths(h)) => (*h as f64 / 100.0).to_string(),
        (_, Value::Family(family)) => family.clone(),
        (Kind::Flag(word), Value::Flag(true)) => word.into(),
        (_, Value::Flag(_)) => "normal".into(),
    }
}

/// The value of `path`: its own, its link's, or for a colour-blind key the standard one.
fn get<'a>(values: &'a BTreeMap<&'static str, Value>, path: &str) -> Option<&'a Value> {
    let key = keys::find(path)?;
    values
        .get(key.path)
        .or_else(|| key.link.and_then(|link| values.get(link)))
        .or_else(|| path.strip_prefix("colorblind.").and_then(|p| values.get(p)))
        .or(matches!(key.kind, Kind::Flag(_)).then_some(&UNSET_FLAG))
}

type Vars = BTreeMap<String, String>;

/// The CSS variables, the colour-blind ones, and the terminal's look.
fn output(values: &BTreeMap<&'static str, Value>) -> (Vars, Vars, ThemeTerminal) {
    let mut vars = Vars::new();
    let mut colorblind = Vars::new();
    let mut terminal = ThemeTerminal {
        colors: BTreeMap::new(),
        line_height: 0.0,
        font_family: String::new(),
        font_size: 0.0,
    };
    for key in keys::all() {
        // A colour-blind key unset keeps the standard one: nothing to write.
        let value = match key.out {
            Out::Colorblind(_) => values.get(key.path),
            _ => get(values, key.path),
        };
        let Some(value) = value else { continue };
        let written = text(key.kind, value);
        match key.out {
            Out::Var(var) => {
                vars.insert(var.into(), written);
            }
            Out::Colorblind(var) => {
                colorblind.insert(var.into(), written);
            }
            Out::Term(fields) => {
                for field in fields {
                    terminal.colors.insert((*field).into(), written.clone());
                }
            }
            Out::TermLineHeight => terminal.line_height = written.parse().unwrap_or_default(),
            Out::TermFamily => terminal.font_family = written,
            Out::TermSize => {
                let size = written.trim_end_matches("px");
                terminal.font_size = size.parse().unwrap_or_default();
            }
        }
    }
    (vars, colorblind, terminal)
}

/// The checked pairs under AA, but those the built-in `root` accepts while both colours are
/// still its own.
fn warnings(
    values: &BTreeMap<&'static str, Value>,
    root: &str,
    builtin: &BTreeMap<&'static str, Value>,
) -> Vec<ContrastWarning> {
    let colour = |path: &str| match get(values, path) {
        Some(Value::Color(rgb, alpha)) => Some((*rgb, f64::from(*alpha) / 255.0)),
        _ => None,
    };
    let mut warnings = Vec::new();
    // The frame's pairs (34.1) say nothing new while `colors.window` is the panel's colour (as
    // when it is unset): the panel's pairs already said it.
    let frame_is_panel = colour("colors.window") == colour("colors.panel");
    for pair in keys::pairs() {
        if frame_is_panel && pair.on.iter().any(|on| on == "colors.window") {
            continue;
        }
        let layers: Option<Vec<(Rgb, f64)>> = pair.on.iter().map(|p| colour(p)).collect();
        let (Some(text), Some(layers)) = (colour(&pair.text), layers) else {
            continue;
        };
        let accepted = keys::ACCEPTED
            .iter()
            .any(|(id, text, on)| *id == root && *text == pair.text && [*on] == pair.on[..]);
        let own = |path: &String| get(values, path) == get(builtin, path);
        if accepted && own(&pair.text) && pair.on.iter().all(own) {
            continue;
        }
        let (base, tints) = layers.split_first().unwrap_or((&([0, 0, 0], 1.0), &[]));
        let under = tints.iter().fold(base.0, |under, (rgb, alpha)| {
            contrast::over(*rgb, *alpha, under)
        });
        let needs = if pair.large {
            contrast::AA_LARGE
        } else {
            contrast::AA_TEXT
        };
        let ratio = contrast::ratio(text, (under, base.1));
        if !ratio.is_some_and(|ratio| ratio >= needs) {
            warnings.push(ContrastWarning {
                text: pair.text.clone(),
                background: pair.on.join(" + "),
                // Rounded down, so a failing pair never shows a passing ratio.
                ratio: ratio.map(|r| (r * 100.0).floor() / 100.0),
                needs,
            });
        }
    }
    warnings
}

#[cfg(test)]
mod tests;

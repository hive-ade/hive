//! A plugin's manifest, `hive-plugin.json` (schema 1, spike §5, §6, §8): every key typed and
//! checked, never trusted. A key it does not know, or a value out of its shape or limits, is a
//! problem, and a plugin with any problem is never loaded: an author sees every one at once
//! (`hive plugin check`) instead of a plugin that half works.
//!
//! What each contribution does is its own task's (31.2b grammars, 31.2c themes and servers,
//! 31.2d commands, 31.2e layout, 31.2f–h code, views and status items): here they are read into
//! typed fields with the checks of their shape, which those tasks extend.

pub mod language;

use std::collections::BTreeSet;

use hive_protocol::CodeServerSetting;
use hive_protocol::plugin::{Contributions, Permissions};
use serde_json::{Map, Value as Json};

use super::layout::{Known, RESERVED};
use super::{ID_LIMIT, NAME_LIMIT, clip, is_id, quote, shipped};
pub use language::{Language, Origin};

/// The manifest's file name, at the plugin folder's root.
pub const FILE: &str = "hive-plugin.json";
/// The only manifest schema (`"schema": 1`).
pub const SCHEMA: u64 = 1;
/// The plugin API this Hive runs (spike §8): a manifest's `api` names a major it supports and a
/// minor at most this one's. 1.1 added the key `languages` alone (38.21b): the code's world is
/// still `hive:plugin@1.0.0`, and a 1.0 plugin is read as before.
pub const API: (u64, u64) = (1, 1);
/// The API that added `languages`.
const LANGUAGES_API: (u64, u64) = (1, 1);

/// The most grammars, themes, language servers, commands, views, status items, layout changes
/// and settings of one plugin.
pub const GRAMMAR_LIMIT: usize = 16;
pub const THEME_LIMIT: usize = 16;
pub const SERVER_LIMIT: usize = 8;
pub const COMMAND_LIMIT: usize = 64;
pub const VIEW_LIMIT: usize = 16;
pub const STATUS_LIMIT: usize = 8;
pub const LAYOUT_LIMIT: usize = 64;
pub const SETTING_LIMIT: usize = 32;
/// The most hosts in `network`, programs in `process` and authors.
pub const HOST_LIMIT: usize = 32;
pub const PROGRAM_LIMIT: usize = 16;
pub const AUTHOR_LIMIT: usize = 16;
/// The most characters of a description, an author, a repository URL and a version.
pub const DESCRIPTION_LIMIT: usize = 256;
pub const AUTHOR_TEXT_LIMIT: usize = 128;
pub const URL_LIMIT: usize = 512;
pub const VERSION_LIMIT: usize = 64;
/// The most bytes of a text setting's default (spike §5.7).
pub const TEXT_SETTING_LIMIT: usize = 256;
/// The most choices of a `choice` setting.
pub const CHOICE_LIMIT: usize = 32;
/// The shortest `timer` event, in seconds (spike §5.6), and the longest (a day).
pub const TIMER_MIN: u64 = 10;
pub const TIMER_MAX: u64 = 86_400;
/// The highest `order` of a layout change.
pub const ORDER_MAX: u64 = 99;
/// The most characters of a layout id or slot (`statusbar.version`, `<plugin>.<id>`).
pub const LAYOUT_ID_LIMIT: usize = 97;
/// The longest host name.
const HOST_TEXT_LIMIT: usize = 253;
/// The longest program name.
const PROGRAM_TEXT_LIMIT: usize = 64;

/// A checked manifest.
#[derive(Debug, Clone, PartialEq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    /// The API it was built for: `(major, minor)`.
    pub api: (u64, u64),
    pub description: String,
    pub authors: Vec<String>,
    /// An `https://` URL.
    pub repository: Option<String>,
    pub permissions: Permissions,
    pub grammars: Vec<String>,
    pub themes: Vec<String>,
    pub servers: Vec<CodeServerSetting>,
    pub languages: Vec<Language>,
    pub commands: Vec<Command>,
    pub views: Vec<View>,
    pub status: Vec<Status>,
    pub layout: Vec<Layout>,
    pub events: Events,
    pub settings: Vec<Setting>,
}

/// A palette command (spike §5.4): `<plugin>.<id>` in the keymap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub id: String,
    pub label: String,
    /// The view it opens, when it only opens one (data); otherwise the plugin's code runs it.
    pub view: Option<String>,
}

/// Where a view is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// A view of the right panel's rail.
    Panel,
    /// A tab of the worktree's tab bar, opened by a command.
    Tab,
}

/// A view the plugin's code renders (spike §5.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub id: String,
    pub label: String,
    /// A name from Hive's icon set.
    pub icon: String,
    pub place: Place,
}

/// Which side of the status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// A status bar item the plugin's code fills (spike §5.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub id: String,
    pub side: Side,
}

/// A layout change (spike §5.5): its element and slot are known ones ([`super::layout`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Layout {
    Hide { id: String },
    Move { id: String, to: String, order: u64 },
}

impl Layout {
    /// The element it changes.
    pub fn id(&self) -> &str {
        match self {
            Self::Hide { id } | Self::Move { id, .. } => id,
        }
    }
}

/// The events the plugin's code is called for (spike §5.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Events {
    pub worktree_shown: bool,
    pub file_saved: bool,
    pub agent_state: bool,
    /// Every this many seconds.
    pub timer: Option<u64>,
}

/// A setting the plugin declares (spike §5.7).
#[derive(Debug, Clone, PartialEq)]
pub struct Setting {
    pub key: String,
    pub label: String,
    pub kind: SettingKind,
}

/// A setting's type, with its default.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingKind {
    Boolean {
        default: bool,
    },
    Number {
        min: f64,
        max: f64,
        default: f64,
    },
    Text {
        default: String,
    },
    Choice {
        choices: Vec<String>,
        default: String,
    },
    /// Kept in the Keychain (Q11), never in a file; no default.
    Secret,
}

impl Manifest {
    /// Whether it needs code (`plugin.wasm`): a command that does more than open a view, a
    /// view, a status item or an event.
    pub fn has_logic(&self) -> bool {
        let events = self.events;
        self.commands.iter().any(|command| command.view.is_none())
            || !self.views.is_empty()
            || !self.status.is_empty()
            || events.worktree_shown
            || events.file_saved
            || events.agent_state
            || events.timer.is_some()
    }

    /// How many of each contribution, `code` saying whether it has `plugin.wasm`.
    pub fn contributions(&self, code: bool) -> Contributions {
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        Contributions {
            grammars: count(self.grammars.len()),
            themes: count(self.themes.len()),
            servers: count(self.servers.len()),
            commands: count(self.commands.len()),
            views: count(self.views.len()),
            status: count(self.status.len()),
            layout: count(self.layout.len()),
            settings: count(self.settings.len()),
            code,
        }
    }
}

/// The manifest from `bytes`, a folder's or a Git repository's, with every problem; `None` when
/// it is not a JSON object.
pub fn parse(bytes: &[u8]) -> (Option<Manifest>, Vec<String>) {
    parse_from(bytes, Origin::Outside)
}

/// [`parse`], for a manifest from `origin`.
pub fn parse_from(bytes: &[u8], origin: Origin) -> (Option<Manifest>, Vec<String>) {
    let mut read = Reader::manifest();
    let json: Json = match serde_json::from_slice(bytes) {
        Ok(json) => json,
        Err(e) => {
            let text = e.to_string();
            let what = text
                .rsplit_once(" at line ")
                .map_or(text.as_str(), |(w, _)| w);
            let line = format!("{FILE} line {}, column {}: {what}", e.line(), e.column());
            return (None, vec![line]);
        }
    };
    let Json::Object(top) = json else {
        return (None, vec![format!("{FILE}: a manifest is a JSON object")]);
    };
    read.unknown("", &top, TOP_KEYS);
    match top.get("schema") {
        Some(value) if value.as_u64() == Some(SCHEMA) => {}
        Some(value) => read.problem(format!(
            "schema must be {SCHEMA}, the only one this Hive reads (got {})",
            quote(value)
        )),
        None => read.problem(format!("schema is missing: write \"schema\": {SCHEMA}")),
    }
    let api = read.api(top.get("api"));
    let id = match top.get("id") {
        // Hive's own element ids start with these (31.2e): a plugin's never does.
        Some(Json::String(id)) if RESERVED.contains(&id.as_str()) => {
            read.problem(format!(
                "id {id} is Hive's own: {} are reserved",
                RESERVED.join(", ")
            ));
            String::new()
        }
        // Hive's own languages, and the servers it installs, are kept by these (38.21c). A plugin without languages, all
        // that API 1.0 has, keeps the name it had.
        Some(Json::String(id))
            if origin != Origin::Shipped
                && top.contains_key("languages")
                && shipped::ids().contains(id) =>
        {
            read.problem(format!(
                "id {id} is Hive's own, for a plugin with languages: so are {}",
                shipped::ids().join(", ")
            ));
            String::new()
        }
        Some(Json::String(id)) if is_id(id) => id.clone(),
        Some(value) => {
            read.problem(format!(
                "id must be lower case letters, digits and '-', starting with a letter or a digit, at most {ID_LIMIT} characters (got {})",
                quote(value)
            ));
            String::new()
        }
        None => {
            read.problem("id is missing".into());
            String::new()
        }
    };
    let name = read.required_line("name", top.get("name"), NAME_LIMIT);
    let version = read.version(top.get("version"));
    let description = top
        .get("description")
        .map(|value| read.line("description", value, DESCRIPTION_LIMIT))
        .unwrap_or_default();
    let authors = read.list(
        "authors",
        top.get("authors"),
        AUTHOR_LIMIT,
        |read, at, value| Some(read.line(at, value, AUTHOR_TEXT_LIMIT)).filter(|a| !a.is_empty()),
    );
    let repository = top.get("repository").map(|value| read.url(value));
    let permissions = read.permissions(top.get("permissions"));
    let grammars = read.files("grammars", top.get("grammars"), GRAMMAR_LIMIT);
    let themes = read.files("themes", top.get("themes"), THEME_LIMIT);
    let servers = read.list(
        "servers",
        top.get("servers"),
        SERVER_LIMIT,
        |read, at, value| read.server(at, value, &permissions),
    );
    let languages = read.languages(top.get("languages"), origin, &permissions);
    if top.contains_key("languages") && api < LANGUAGES_API {
        read.problem(format!(
            "languages needs \"api\": \"{}.{}\"",
            LANGUAGES_API.0, LANGUAGES_API.1
        ));
    }
    let views = read.list("views", top.get("views"), VIEW_LIMIT, Reader::view);
    let status = read.list("status", top.get("status"), STATUS_LIMIT, Reader::status);
    let commands = read.list(
        "commands",
        top.get("commands"),
        COMMAND_LIMIT,
        |read, at, value| read.command(at, value, &views),
    );
    read.unique("commands", commands.iter().map(|c| c.id.as_str()));
    // Both are `<plugin>.<id>` in the layout (spike §5.5).
    let items = views.iter().map(|v| v.id.as_str());
    read.unique(
        "views and status",
        items.chain(status.iter().map(|s| s.id.as_str())),
    );
    // Each names an element of Hive's or of this plugin, and a slot it may go in; one of
    // another plugin's is checked once the plugins in use are known (31.2e).
    let own = Known::own(&id, &views, &status);
    let layout = read.list(
        "layout",
        top.get("layout"),
        LAYOUT_LIMIT,
        |read, at, value| {
            let change = read.layout(at, value)?;
            read.allowed(at, change, &own)
        },
    );
    let events = read.events(top.get("events"), &permissions);
    let settings = read.settings(top.get("settings"));
    let manifest = Manifest {
        id,
        name,
        version,
        api,
        description,
        authors,
        repository: repository.flatten(),
        permissions,
        grammars,
        themes,
        servers,
        languages,
        commands,
        views,
        status,
        layout,
        events,
        settings,
    };
    (Some(manifest), read.problems)
}

const TOP_KEYS: &[&str] = &[
    "$schema",
    "schema",
    "api",
    "id",
    "name",
    "version",
    "description",
    "authors",
    "repository",
    "permissions",
    "grammars",
    "themes",
    "servers",
    "languages",
    "commands",
    "views",
    "status",
    "layout",
    "events",
    "settings",
];
const PERMISSION_KEYS: &[&str] = &["files", "network", "process", "agents", "notify"];
const SERVER_KEYS: &[&str] = &["language", "files", "program", "args"];
const COMMAND_KEYS: &[&str] = &["id", "label", "view"];
const VIEW_KEYS: &[&str] = &["id", "label", "icon", "place"];
const STATUS_KEYS: &[&str] = &["id", "side"];
const HIDE_KEYS: &[&str] = &["hide"];
const MOVE_KEYS: &[&str] = &["move", "to", "order"];
const EVENT_KEYS: &[&str] = &["worktree-shown", "file-saved", "agent-state", "timer"];
const BOOLEAN_KEYS: &[&str] = &["key", "type", "label", "default"];
const NUMBER_KEYS: &[&str] = &["key", "type", "label", "default", "min", "max"];
const TEXT_KEYS: &[&str] = &["key", "type", "label", "default"];
const CHOICE_KEYS: &[&str] = &["key", "type", "label", "default", "choices"];
const SECRET_KEYS: &[&str] = &["key", "type", "label"];

/// Every key a plugin's manifest may hold, by where (`permissions.network`, `views[].icon`):
/// what `docs/plugins.md` must name. Not the keys of `existing`'s objects, which only Hive's own
/// manifests may write (38.21b, `docs/architecture.md`).
pub const KEYS: [(&str, &[&str]); 19] = [
    ("", TOP_KEYS),
    ("permissions.", PERMISSION_KEYS),
    ("servers[].", SERVER_KEYS),
    ("languages[].", language::LANGUAGE_KEYS),
    ("languages[].server.", language::SERVER_KEYS),
    ("languages[].server.needs[].", language::NEED_KEYS),
    ("languages[].server.get.", language::PLATFORM_KEYS),
    ("languages[].server.get.*.", language::GET_KEYS),
    ("commands[].", COMMAND_KEYS),
    ("views[].", VIEW_KEYS),
    ("status[].", STATUS_KEYS),
    ("layout[].", HIDE_KEYS),
    ("layout[].", MOVE_KEYS),
    ("events.", EVENT_KEYS),
    ("settings[].", BOOLEAN_KEYS),
    ("settings[].", NUMBER_KEYS),
    ("settings[].", TEXT_KEYS),
    ("settings[].", CHOICE_KEYS),
    ("settings[].", SECRET_KEYS),
];

/// The user's own `layout` in the settings (31.2e, Q4): each change read as a manifest's is,
/// with its index, and a problem for each one that is not right (`layout[2].to must be …`),
/// which is then left out. At most [`LAYOUT_LIMIT`] are read. Whether its element and slot are
/// known is [`super::layout`]'s.
pub fn user_layout(value: &Json) -> (Vec<(usize, Layout)>, Vec<String>) {
    let mut read = Reader {
        file: None,
        problems: Vec::new(),
    };
    let Some(items) = value.as_array() else {
        let got = quote(value);
        read.problem(format!("layout must be a list of changes (got {got})"));
        return (Vec::new(), read.problems);
    };
    if items.len() > LAYOUT_LIMIT {
        read.problem(format!(
            "layout holds {} changes: only the first {LAYOUT_LIMIT} are used",
            items.len()
        ));
    }
    let mut changes = Vec::new();
    for (i, value) in items.iter().take(LAYOUT_LIMIT).enumerate() {
        if let Some(change) = read.layout(&format!("layout[{i}]"), value) {
            changes.push((i, change));
        }
    }
    (changes, read.problems)
}

/// Reads a manifest's values (or the settings' `layout`), keeping a problem for each one that
/// is not right.
struct Reader {
    /// What each problem starts with: the manifest's name; `None` in the settings, whose
    /// problems name their key only, as the keymap's do.
    file: Option<&'static str>,
    problems: Vec<String>,
}

impl Reader {
    /// The manifest's reader.
    fn manifest() -> Self {
        Self {
            file: Some(FILE),
            problems: Vec::new(),
        }
    }

    fn problem(&mut self, line: String) {
        match self.file {
            Some(file) => self.problems.push(format!("{file}: {line}")),
            None => self.problems.push(line),
        }
    }

    /// A problem for each key of `map` (at `at`) that is not one of `known`.
    fn unknown(&mut self, at: &str, map: &Map<String, Json>, known: &[&str]) {
        let what = if self.file.is_some() {
            "a manifest key"
        } else {
            "a key of a layout change"
        };
        for key in map.keys().filter(|key| !known.contains(&key.as_str())) {
            let key = clip(&format!("{at}{key}"));
            self.problem(format!("{key} is not {what}"));
        }
    }

    /// `change` at `at` when [`Known`] allows it, else a problem.
    fn allowed(&mut self, at: &str, change: Layout, known: &Known) -> Option<Layout> {
        match known.refused(&change) {
            Some(why) => {
                self.problem(format!("{at}.{why}"));
                None
            }
            None => Some(change),
        }
    }

    /// `value` as an object, or a problem.
    fn object<'a>(&mut self, at: &str, value: &'a Json) -> Option<&'a Map<String, Json>> {
        let map = value.as_object();
        if map.is_none() {
            self.problem(format!("{at} must be an object (got {})", quote(value)));
        }
        map
    }

    /// A one-line text of 1 to `limit` characters, trimmed; empty after a problem.
    fn line(&mut self, at: &str, value: &Json, limit: usize) -> String {
        match value.as_str().and_then(|text| line(text, limit)) {
            Some(text) => text,
            None => {
                self.problem(format!(
                    "{at} must be 1 to {limit} characters, without control or invisible characters (got {})",
                    quote(value)
                ));
                String::new()
            }
        }
    }

    fn required_line(&mut self, at: &str, value: Option<&Json>, limit: usize) -> String {
        match value {
            Some(value) => self.line(at, value, limit),
            None => {
                self.problem(format!("{at} is missing"));
                String::new()
            }
        }
    }

    /// `api`: `"<major>.<minor>"` that this Hive runs.
    fn api(&mut self, value: Option<&Json>) -> (u64, u64) {
        let Some(value) = value else {
            // The one every Hive reads.
            self.problem("api is missing: write \"api\": \"1.0\"".into());
            return API;
        };
        let Some(api) = value.as_str().and_then(api) else {
            self.problem(format!("api must be like \"1.0\" (got {})", quote(value)));
            return API;
        };
        if api.0 != API.0 {
            self.problem(format!(
                "plugin API {}.{} is not supported: this Hive runs plugin API {}.x",
                api.0, api.1, API.0
            ));
        } else if api.1 > API.1 {
            self.problem(format!(
                "needs Hive with plugin API {}.{}: this one runs {}.{}",
                api.0, api.1, API.0, API.1
            ));
        }
        api
    }

    /// `version`: `MAJOR.MINOR.PATCH`, with an optional `-pre-release`.
    fn version(&mut self, value: Option<&Json>) -> String {
        let Some(value) = value else {
            self.problem("version is missing".into());
            return String::new();
        };
        match value.as_str().filter(|text| is_version(text)) {
            Some(version) => version.to_owned(),
            None => {
                self.problem(format!(
                    "version must be like 1.2.3 or 1.2.3-beta.1, at most {VERSION_LIMIT} characters (got {})",
                    quote(value)
                ));
                String::new()
            }
        }
    }

    /// `repository`: an `https://` URL.
    fn url(&mut self, value: &Json) -> Option<String> {
        let url = value.as_str().filter(|text| is_https(text));
        if url.is_none() {
            self.problem(format!(
                "repository must be an https:// URL of at most {URL_LIMIT} characters (got {})",
                quote(value)
            ));
        }
        url.map(str::to_owned)
    }

    /// The array at `at`, at most `limit` items, each read by `item`; a problem for the rest.
    fn list<T>(
        &mut self,
        at: &str,
        value: Option<&Json>,
        limit: usize,
        mut item: impl FnMut(&mut Self, &str, &Json) -> Option<T>,
    ) -> Vec<T> {
        let Some(value) = value else {
            return Vec::new();
        };
        let Some(items) = value.as_array() else {
            self.problem(format!("{at} must be an array (got {})", quote(value)));
            return Vec::new();
        };
        if items.len() > limit {
            self.problem(format!(
                "{at} must hold at most {limit} items (got {})",
                items.len()
            ));
            return Vec::new();
        }
        let read = items.iter().enumerate();
        read.filter_map(|(i, value)| item(self, &format!("{at}[{i}]"), value))
            .collect()
    }

    /// A problem for each id of `ids` already seen.
    fn unique<'a>(&mut self, at: &str, ids: impl Iterator<Item = &'a str>) {
        let mut seen = BTreeSet::new();
        for id in ids {
            if !seen.insert(id) {
                self.problem(format!("{at}: {} is used twice", clip(id)));
            }
        }
    }

    /// An id of a command, view or status item: as a plugin's.
    fn id(&mut self, at: &str, value: Option<&Json>) -> Option<String> {
        match value {
            Some(Json::String(id)) if is_id(id) => Some(id.clone()),
            Some(value) => {
                self.problem(format!(
                    "{at}.id must be lower case letters, digits and '-', at most {ID_LIMIT} characters (got {})",
                    quote(value)
                ));
                None
            }
            None => {
                self.problem(format!("{at}.id is missing"));
                None
            }
        }
    }

    /// `value` among `words`, as named; `None` after a problem.
    fn word<'w>(&mut self, at: &str, value: Option<&Json>, words: &[&'w str]) -> Option<&'w str> {
        let found = value
            .and_then(Json::as_str)
            .and_then(|text| words.iter().find(|word| **word == text));
        if found.is_none() {
            let got = value.map_or_else(|| "nothing".to_owned(), quote);
            self.problem(format!(
                "{at} must be one of {} (got {got})",
                words.join(", ")
            ));
        }
        found.copied()
    }

    /// `grammars` or `themes`: files of that folder, `.json`, each named once.
    fn files(&mut self, at: &str, value: Option<&Json>, limit: usize) -> Vec<String> {
        let files = self.list(at, value, limit, |read, item, value| {
            let file = value.as_str().filter(|path| is_data_file(at, path));
            if file.is_none() {
                read.problem(format!(
                    "{item} must name a .json file of the {at}/ folder, like \"{at}/name.json\" (got {})",
                    quote(value)
                ));
            }
            file.map(str::to_owned)
        });
        self.unique(at, files.iter().map(String::as_str));
        files
    }

    /// A language server (28.15's `code.servers` entry, spike §5.3): its program a name, which
    /// `process` must grant.
    fn server(
        &mut self,
        at: &str,
        value: &Json,
        permissions: &Permissions,
    ) -> Option<CodeServerSetting> {
        let map = self.object(at, value)?;
        self.unknown(&format!("{at}."), map, SERVER_KEYS);
        let server: CodeServerSetting = match serde_json::from_value(value.clone()) {
            Ok(server) => server,
            Err(e) => {
                self.problem(format!("{at}: {}", clip(&e.to_string())));
                return None;
            }
        };
        if let Err(why) = crate::settings::server(at, &server) {
            self.problem(why);
            return None;
        }
        if !is_program(&server.program) {
            self.problem(format!(
                "{at}.program must be a program's name, found on the login PATH (got {})",
                quote(&Json::from(server.program.as_str()))
            ));
            return None;
        }
        if !permissions.process.contains(&server.program) {
            self.problem(format!(
                "{at}: runs {}, which \"permissions\": {{\"process\": [...]}} must name",
                server.program
            ));
            return None;
        }
        Some(server)
    }

    /// A command: `{id, label, view?}`, `view` one of the plugin's views.
    fn command(&mut self, at: &str, value: &Json, views: &[View]) -> Option<Command> {
        let map = self.object(at, value)?;
        self.unknown(&format!("{at}."), map, COMMAND_KEYS);
        let id = self.id(at, map.get("id"));
        let label = self.required_line(&format!("{at}.label"), map.get("label"), NAME_LIMIT);
        let view = match map.get("view") {
            None => None,
            Some(Json::String(view)) if views.iter().any(|v| v.id == *view) => Some(view.clone()),
            Some(value) => {
                self.problem(format!(
                    "{at}.view must name one of the plugin's views (got {})",
                    quote(value)
                ));
                return None;
            }
        };
        let label = Some(label).filter(|label| !label.is_empty())?;
        Some(Command {
            id: id?,
            label,
            view,
        })
    }

    /// A view: `{id, label, icon, place}`.
    fn view(&mut self, at: &str, value: &Json) -> Option<View> {
        let map = self.object(at, value)?;
        self.unknown(&format!("{at}."), map, VIEW_KEYS);
        let id = self.id(at, map.get("id"));
        let label = self.required_line(&format!("{at}.label"), map.get("label"), NAME_LIMIT);
        let icon = match map.get("icon") {
            Some(Json::String(icon)) if super::view::ICONS.contains(&icon.as_str()) => {
                Some(icon.clone())
            }
            other => {
                let got = other.map_or_else(|| "nothing".to_owned(), quote);
                self.problem(format!(
                    "{at}.icon must name an icon of Hive's set, such as \"box\" (got {got})"
                ));
                None
            }
        };
        let place = match self.word(&format!("{at}.place"), map.get("place"), &["panel", "tab"]) {
            Some("panel") => Some(Place::Panel),
            Some(_) => Some(Place::Tab),
            None => None,
        };
        let label = Some(label).filter(|label| !label.is_empty())?;
        Some(View {
            id: id?,
            label,
            icon: icon?,
            place: place?,
        })
    }

    /// A status item: `{id, side}`.
    fn status(&mut self, at: &str, value: &Json) -> Option<Status> {
        let map = self.object(at, value)?;
        self.unknown(&format!("{at}."), map, STATUS_KEYS);
        let id = self.id(at, map.get("id"));
        let side = match self.word(&format!("{at}.side"), map.get("side"), &["left", "right"]) {
            Some("left") => Some(Side::Left),
            Some(_) => Some(Side::Right),
            None => None,
        };
        Some(Status {
            id: id?,
            side: side?,
        })
    }

    /// A layout change: `{hide}` or `{move, to, order?}`.
    fn layout(&mut self, at: &str, value: &Json) -> Option<Layout> {
        let map = self.object(at, value)?;
        let mut name = |key: &str, value: Option<&Json>| match value {
            Some(Json::String(id)) if is_layout_id(id) => Some(id.clone()),
            other => {
                let got = other.map_or_else(|| "nothing".to_owned(), quote);
                self.problem(format!(
                    "{at}.{key} must be an element's or a slot's id, like \"statusbar.version\" (got {got})"
                ));
                None
            }
        };
        if let Some(hide) = map.get("hide") {
            let id = name("hide", Some(hide));
            self.unknown(&format!("{at}."), map, HIDE_KEYS);
            return Some(Layout::Hide { id: id? });
        }
        if map.contains_key("move") {
            let id = name("move", map.get("move"));
            let to = name("to", map.get("to"));
            self.unknown(&format!("{at}."), map, MOVE_KEYS);
            let order = match map.get("order") {
                None => Some(0),
                Some(value) => {
                    let order = value.as_u64().filter(|order| *order <= ORDER_MAX);
                    if order.is_none() {
                        self.problem(format!(
                            "{at}.order must be a whole number from 0 to {ORDER_MAX} (got {})",
                            quote(value)
                        ));
                    }
                    order
                }
            };
            return Some(Layout::Move {
                id: id?,
                to: to?,
                order: order?,
            });
        }
        self.problem(format!(
            "{at} must be {{\"hide\": <id>}} or {{\"move\": <id>, \"to\": <slot>}} (got {})",
            quote(value)
        ));
        None
    }

    /// `events`: `{"worktree-shown": true, "file-saved": true, "agent-state": true,
    /// "timer": <seconds>}`, each optional; `file-saved` needs `files`, `agent-state` `agents`.
    fn events(&mut self, value: Option<&Json>, permissions: &Permissions) -> Events {
        let mut events = Events::default();
        let Some(map) = value.and_then(|value| self.object("events", value)) else {
            return events;
        };
        self.unknown("events.", map, EVENT_KEYS);
        let flags = [
            ("worktree-shown", &mut events.worktree_shown, true),
            ("file-saved", &mut events.file_saved, permissions.files),
            ("agent-state", &mut events.agent_state, permissions.agents),
        ];
        for (key, flag, allowed) in flags {
            let Some(value) = map.get(key) else { continue };
            match value.as_bool() {
                Some(on) if on && !allowed => {
                    let permission = if key == "file-saved" {
                        "files"
                    } else {
                        "agents"
                    };
                    self.problem(format!(
                        "events.{key} needs \"permissions\": {{\"{permission}\": \"read\"}}"
                    ));
                }
                Some(on) => *flag = on,
                None => self.problem(format!(
                    "events.{key} must be true or false (got {})",
                    quote(value)
                )),
            }
        }
        if let Some(value) = map.get("timer") {
            events.timer = value
                .as_u64()
                .filter(|seconds| (TIMER_MIN..=TIMER_MAX).contains(seconds));
            if events.timer.is_none() {
                self.problem(format!(
                    "events.timer must be a whole number of seconds from {TIMER_MIN} to {TIMER_MAX} (got {})",
                    quote(value)
                ));
            }
        }
        events
    }

    /// `permissions` (spike §6): `files: "read"`, `network: [hosts]`, `process: [programs]`,
    /// `agents: "read"`, `notify: true`.
    fn permissions(&mut self, value: Option<&Json>) -> Permissions {
        let mut permissions = Permissions::default();
        let Some(map) = value.and_then(|value| self.object("permissions", value)) else {
            return permissions;
        };
        self.unknown("permissions.", map, PERMISSION_KEYS);
        for (key, flag) in [
            ("files", &mut permissions.files),
            ("agents", &mut permissions.agents),
        ] {
            let Some(value) = map.get(key) else { continue };
            *flag = value.as_str() == Some("read");
            if !*flag {
                self.problem(format!(
                    "permissions.{key} must be \"read\" (got {})",
                    quote(value)
                ));
            }
        }
        if let Some(value) = map.get("notify") {
            match value.as_bool() {
                Some(on) => permissions.notify = on,
                None => self.problem(format!(
                    "permissions.notify must be true or false (got {})",
                    quote(value)
                )),
            }
        }
        let network = map.get("network");
        permissions.network = self.list("permissions.network", network, HOST_LIMIT, |read, at, value| {
            let host = value.as_str().filter(|host| is_host(host));
            if host.is_none() {
                read.problem(format!(
                    "{at} must be a host name like \"api.github.com\" or \"*.sentry.io\": no address, no localhost, no port (got {})",
                    quote(value)
                ));
            }
            host.map(str::to_owned)
        });
        self.unique(
            "permissions.network",
            permissions.network.iter().map(String::as_str),
        );
        let process = map.get("process");
        permissions.process = self.list(
            "permissions.process",
            process,
            PROGRAM_LIMIT,
            |read, at, value| {
                let program = value.as_str().filter(|program| is_program(program));
                if program.is_none() {
                    read.problem(format!(
                        "{at} must be a program's name like \"docker\", never a path (got {})",
                        quote(value)
                    ));
                }
                program.map(str::to_owned)
            },
        );
        self.unique(
            "permissions.process",
            permissions.process.iter().map(String::as_str),
        );
        permissions
    }

    /// `settings`: `{<key>: {type, label, …}}`.
    fn settings(&mut self, value: Option<&Json>) -> Vec<Setting> {
        let settings = self.list("settings", value, SETTING_LIMIT, |read, at, value| {
            let map = read.object(at, value)?;
            let key = match map.get("key") {
                Some(Json::String(key)) if is_id(key) => key.clone(),
                other => {
                    let got = other.map_or_else(|| "nothing".to_owned(), quote);
                    read.problem(format!(
                        "{at}.key must be lower case letters, digits and '-', at most {ID_LIMIT} characters (got {got})"
                    ));
                    return None;
                }
            };
            read.setting(at, &key, map)
        });
        self.unique("settings", settings.iter().map(|s| s.key.as_str()));
        settings
    }

    /// One setting, by its `type`.
    fn setting(&mut self, at: &str, key: &str, map: &Map<String, Json>) -> Option<Setting> {
        let label = self.required_line(&format!("{at}.label"), map.get("label"), NAME_LIMIT);
        let types = ["boolean", "number", "text", "choice", "secret"];
        let kind = self.word(&format!("{at}.type"), map.get("type"), &types)?;
        let default = map.get("default");
        let fail = |read: &mut Self, what: String| {
            // Only ever called with a default given.
            let got = default.map(quote).unwrap_or_default();
            read.problem(format!("{at}.default must be {what} (got {got})"));
            None
        };
        let kind = match kind {
            "boolean" => {
                self.unknown(&format!("{at}."), map, BOOLEAN_KEYS);
                match default.map(Json::as_bool) {
                    None => Some(SettingKind::Boolean { default: false }),
                    Some(Some(default)) => Some(SettingKind::Boolean { default }),
                    Some(None) => fail(self, "true or false".into()),
                }
            }
            "number" => {
                self.unknown(&format!("{at}."), map, NUMBER_KEYS);
                self.number(at, map)
            }
            "text" => {
                self.unknown(&format!("{at}."), map, TEXT_KEYS);
                let text = default.map(|value| value.as_str().filter(|t| is_text_setting(t)));
                match text {
                    None => Some(SettingKind::Text {
                        default: String::new(),
                    }),
                    Some(Some(text)) => Some(SettingKind::Text {
                        default: text.to_owned(),
                    }),
                    Some(None) => fail(
                        self,
                        format!(
                            "text of at most {TEXT_SETTING_LIMIT} bytes, without control characters"
                        ),
                    ),
                }
            }
            "choice" => {
                self.unknown(&format!("{at}."), map, CHOICE_KEYS);
                self.choice(at, map)
            }
            _ => {
                self.unknown(&format!("{at}."), map, SECRET_KEYS);
                Some(SettingKind::Secret)
            }
        };
        let label = Some(label).filter(|label| !label.is_empty())?;
        Some(Setting {
            key: key.to_owned(),
            label,
            kind: kind?,
        })
    }

    /// A `number` setting: finite `min` ≤ `max`, the default between them (`min` when none).
    fn number(&mut self, at: &str, map: &Map<String, Json>) -> Option<SettingKind> {
        let mut bound = |key: &str| match map.get(key) {
            Some(value) if value.as_f64().is_some_and(f64::is_finite) => value.as_f64(),
            other => {
                let got = other.map_or_else(|| "nothing".to_owned(), quote);
                self.problem(format!("{at}.{key} must be a number (got {got})"));
                None
            }
        };
        let (min, max) = (bound("min"), bound("max"));
        let (min, max) = (min?, max?);
        if min > max {
            self.problem(format!("{at}: min must not be above max"));
            return None;
        }
        let default = match map.get("default") {
            None => min,
            Some(value) => match value.as_f64().filter(|n| (min..=max).contains(n)) {
                Some(default) => default,
                None => {
                    self.problem(format!(
                        "{at}.default must be a number from {min} to {max} (got {})",
                        quote(value)
                    ));
                    return None;
                }
            },
        };
        Some(SettingKind::Number { min, max, default })
    }

    /// A `choice` setting: 1 to [`CHOICE_LIMIT`] distinct one-line choices, the default one of
    /// them (the first when none).
    fn choice(&mut self, at: &str, map: &Map<String, Json>) -> Option<SettingKind> {
        let choices = map.get("choices");
        let at_choices = format!("{at}.choices");
        let choices = self.list(&at_choices, choices, CHOICE_LIMIT, |read, item, value| {
            let choice = read.line(item, value, NAME_LIMIT);
            Some(choice).filter(|choice| !choice.is_empty())
        });
        self.unique(&at_choices, choices.iter().map(String::as_str));
        let first = choices.first().cloned();
        let Some(first) = first else {
            self.problem(format!(
                "{at_choices} must hold 1 to {CHOICE_LIMIT} choices"
            ));
            return None;
        };
        let default = match map.get("default") {
            None => first,
            Some(Json::String(default)) if choices.contains(default) => default.clone(),
            Some(value) => {
                self.problem(format!(
                    "{at}.default must be one of the choices (got {})",
                    quote(value)
                ));
                return None;
            }
        };
        Some(SettingKind::Choice { choices, default })
    }
}

/// `text` trimmed, when it is 1 to `limit` characters with no control character.
fn line(text: &str, limit: usize) -> Option<String> {
    let text = text.trim();
    let count = text.chars().count();
    // No control character, nor an invisible or format one (U+202E turns the text around).
    let shown = !text.chars().any(crate::adapter::invisible);
    ((1..=limit).contains(&count) && shown).then(|| text.to_owned())
}

/// `<major>.<minor>`, each a number without a leading zero.
fn api(text: &str) -> Option<(u64, u64)> {
    let (major, minor) = text.split_once('.')?;
    Some((number(major)?, number(minor)?))
}

/// A whole number written plainly: digits, no leading zero but `0` itself.
fn number(text: &str) -> Option<u64> {
    let plain = !text.is_empty()
        && text.bytes().all(|b| b.is_ascii_digit())
        && (text == "0" || !text.starts_with('0'));
    plain.then(|| text.parse().ok()).flatten()
}

/// `MAJOR.MINOR.PATCH`, optionally `-` and a pre-release of letters, digits, `.` and `-`.
pub fn is_version(text: &str) -> bool {
    let (core, pre) = match text.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (text, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    // Each dot-separated part of a pre-release is 1 or more letters, digits or `-`.
    let pre_ok = pre.is_none_or(|pre| {
        pre.split('.').all(|part| {
            !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    });
    text.len() <= VERSION_LIMIT
        && parts.len() == 3
        && parts.iter().all(|part| number(part).is_some())
        && pre_ok
}

/// An `https://` URL with a host, of at most [`URL_LIMIT`] characters, with no space or control
/// character.
fn is_https(text: &str) -> bool {
    let rest = text.strip_prefix("https://").unwrap_or_default();
    text.len() <= URL_LIMIT
        && !rest.is_empty()
        && !rest.starts_with('/')
        && !text.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// `<folder>/<name>.json`: one level under `folder`, a plain name (no `..`, no hidden file).
fn is_data_file(folder: &str, path: &str) -> bool {
    let name = path
        .strip_prefix(folder)
        .and_then(|rest| rest.strip_prefix('/'))
        .and_then(|rest| rest.strip_suffix(".json"))
        .unwrap_or_default();
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_';
    let first = name.bytes().next();
    first.is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && name.len() <= ID_LIMIT
        && name.bytes().all(plain)
}

/// A host name `network` may name: lower case labels of letters, digits and `-` (none at a
/// label's ends), at least two of them, optionally under one `*.`; never an address (a last
/// label of digits, or `0x…`, which resolvers read as a number: `127.1`, `0x7f.0x1`),
/// `localhost` or a `.localhost`, `.local` or `.internal` name (Q6).
pub fn is_host(text: &str) -> bool {
    let host = text.strip_prefix("*.").unwrap_or(text);
    let labels: Vec<&str> = host.split('.').collect();
    let label_ok = |label: &&str| {
        (1..=63).contains(&label.len())
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    };
    let last = labels.last().copied().unwrap_or_default();
    let numeric = last.bytes().all(|b| b.is_ascii_digit()) || last.starts_with("0x");
    host.len() <= HOST_TEXT_LIMIT
        && labels.len() >= 2
        && labels.iter().all(label_ok)
        && !numeric
        && !["localhost", "local", "internal"].contains(&last)
}

/// A program's name: letters, digits, `.`, `_`, `+` and `-`, not starting with `.` or `-`, at
/// most 64 characters; never a path.
pub fn is_program(text: &str) -> bool {
    let first = text.bytes().next();
    first.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'+')
        && text.len() <= PROGRAM_TEXT_LIMIT
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
}

/// A layout id or slot: lower case letters, digits, `.` and `-`, starting with a letter or a
/// digit, at most [`LAYOUT_ID_LIMIT`] characters.
fn is_layout_id(text: &str) -> bool {
    let first = text.bytes().next();
    first.is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && text.len() <= LAYOUT_ID_LIMIT
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
}

/// A text setting's default: at most [`TEXT_SETTING_LIMIT`] bytes, no control character.
pub(crate) fn is_text_setting(text: &str) -> bool {
    text.len() <= TEXT_SETTING_LIMIT && !text.chars().any(char::is_control)
}

#[cfg(test)]
mod tests;

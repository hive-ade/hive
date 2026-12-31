//! Hive's signed list of plugins (39.12f, `docs/spike/plugins-languages.md` §5) as the service tells
//! it. The service reads and checks the list and works out everything here from it; the app shows it,
//! and gives back only a plugin's id and what it was shown.

use serde::{Deserialize, Serialize};

use crate::servers::{ServerFailure, ServerVersion};

/// Why an app asks for the list to be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListRead {
    /// The Plugins window opened: from the network at most once an hour.
    Opened,
    /// "Try again": now.
    Again,
    /// The app's own check for updates: once a day.
    Daily,
}

/// The list as Hive has it, and how reading it goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginList {
    /// Its number, which only grows.
    pub serial: u64,
    /// The day it was made (`2026-12-30`).
    pub made: String,
    /// Whether that is long ago (more than 14 days): its date is shown in words.
    pub old: bool,
    /// Whether it is being read from the network now.
    pub reading: bool,
    /// Why the last read gave no new list: this one is the copy Hive has.
    pub problem: Option<ServerFailure>,
    /// Every plugin of it, by id; one withdrawn only while it is installed.
    pub plugins: Vec<ListedPlugin>,
}

/// What a plugin is for, as the list says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListedKind {
    Language,
    Theme,
    /// Also a kind a newer list has.
    #[serde(other)]
    Tool,
}

/// One plugin of the list. Its texts are lines the service cleaned; none is Markdown or HTML.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedPlugin {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub authors: Vec<String>,
    pub kind: ListedKind,
    /// One line about this version.
    pub notes: String,
    /// The day it was added.
    pub added: String,
    /// Where its files come from, and at which tag; `None` for one that has none.
    pub repository: Option<String>,
    pub tag: Option<String>,
    /// What it adds, in words, as Settings' `adds`.
    pub adds: String,
    /// Each permission it asks for, in the install dialog's words.
    pub asks: Vec<String>,
    /// Its language server.
    pub server: Option<ListedServer>,
    /// Why it cannot be installed: it needs a newer Hive, its entry is not right, it was
    /// withdrawn, Hive has no build for this computer.
    pub refused: Option<String>,
    /// Why the version installed was withdrawn: it is off, and only Remove is left.
    pub withdrawn: Option<String>,
    /// The version installed from this entry, or from its Git address; of a language that comes
    /// with Hive, its server's.
    pub installed: Option<String>,
    /// What installing now would replace that with; `None` when it is this very version.
    pub update: Option<ListedUpdate>,
    /// Whether it is being installed, its server's download too.
    pub installing: bool,
    /// Why the last install failed; `None` once another starts.
    pub failed: Option<ServerFailure>,
    /// What this page says, for `install_listed`.
    pub shown: String,
}

/// A listed plugin's language server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedServer {
    pub name: String,
    pub license: Option<String>,
    /// Its page.
    pub home: Option<String>,
    /// Whether it only reads the project, limited to it (`access`: `read`), or may run programs and
    /// use the network, asked of each project.
    pub reads: bool,
    /// The version Hive downloads and its download's bytes on this computer; `None` when it
    /// downloads none here.
    pub offered: Option<ServerVersion>,
    /// The kinds of computer Hive has a build for (`darwin-arm64`, `linux-x64`).
    pub platforms: Vec<String>,
    /// The programs it needs, by name.
    pub needs: Vec<String>,
}

/// What an update changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedUpdate {
    pub version: String,
    /// What it asks that the installed one did not, in words.
    pub asks: Vec<String>,
    /// Whether "Update all" leaves it out: it asks for something new, or its server only read the
    /// project and no longer does.
    pub alone: bool,
}

/// A plugin, or some versions of it, withdrawn from the list: what a remote host is told, which reads
/// no list itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Withdrawal {
    /// The plugin's id.
    pub id: String,
    /// The versions, of the plugin or of its server; `None`: all of them.
    pub versions: Option<Vec<String>>,
    /// Why, as the list's page says it.
    pub why: String,
}

/// The most withdrawals of one message: one for each entry of a list.
pub const WITHDRAWALS: usize = 512;

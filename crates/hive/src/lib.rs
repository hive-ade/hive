//! The `hive` binary: service, bridge and CLI in one executable.

pub mod actions;
pub mod adapter;
pub mod alerts;
pub mod anchor;
#[cfg_attr(windows, path = "windows_archive.rs")]
pub mod archive;
pub mod background;
pub mod bridge;
pub mod browser_cleanup;
pub mod bursts;
pub mod changes;
pub mod checkout;
pub mod class;
pub mod cli;
pub mod code;
pub mod comments;
pub mod commit;
pub mod conflicts;
pub mod contrast;
pub mod cow;
pub mod daemon;
pub mod delete;
pub mod dirs;
pub mod disk_use;
pub mod element;
pub mod fanout;
#[cfg(unix)]
pub mod fds;
pub mod file;
pub mod files;
pub mod fingerprint;
pub mod gh;
pub mod git;
pub mod github;
pub mod glob;
pub mod health;
pub mod hook;
pub mod hunks;
pub mod instructions;
pub mod json_store;
#[cfg(unix)]
pub mod legacy;
#[cfg(unix)]
pub mod locale;
pub mod login_path;
pub mod logins;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod mentions;
pub mod mode;
pub mod moved;
pub mod notes;
pub mod offers;
pub mod osc;
pub mod paths;
pub mod plugins;
pub mod power;
pub mod presence;
pub mod procs;
pub mod projects;
#[cfg(unix)]
pub mod prompt;
pub mod provenance;
pub mod query;
pub mod quote;
pub mod registry;
pub mod reminders;
pub mod resources;
pub mod resume_card;
pub mod review;
pub mod ring;
pub mod rules;
pub mod running;
pub mod scripts;
pub mod search;
pub mod seen;
pub mod seen_texts;
pub mod servers;
pub mod session_watch;
pub mod sessions;
pub mod settings;
pub mod shared;
#[cfg(unix)]
pub mod sharing;
pub mod silences;
pub mod slim;
pub mod snapshot;
pub mod spaces;
pub mod spans;
pub mod states;
pub mod statusline;
pub mod stuck;
pub mod table;
pub mod table_edit;
pub mod terminal;
pub mod terminal_paths;
pub mod theme;
pub mod timeline;
pub mod transcript;
pub mod uninstall;
pub mod usage_history;
#[cfg(test)]
mod waiting;
pub mod watch;
#[cfg(windows)]
pub mod windows;
pub mod workbook;
pub mod workflows;
pub mod worktree;
pub mod worktree_store;
pub mod wrapper;

/// Writes the fake programs tests run (R31.1.1).
#[cfg(unix)]
#[cfg(test)]
#[path = "../tests/support/program.rs"]
mod program;

/// Binary version, compared with the app's in the handshake.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

//! Integration tests: run the real `hive` binary. On Windows only `windows` runs until the
//! service has terminals there (12.5.3).

#[cfg(unix)]
#[cfg(test)]
mod accounts;
#[cfg(unix)]
#[cfg(test)]
mod agents;
#[cfg(unix)]
#[cfg(test)]
mod archives;
#[cfg(unix)]
#[cfg(test)]
mod bridge;
#[cfg(unix)]
#[cfg(test)]
mod browser_cleanup;
#[cfg(unix)]
#[cfg(test)]
mod changes;
#[cfg(unix)]
#[cfg(test)]
mod code;
#[cfg(unix)]
#[cfg(test)]
mod comments;
#[cfg(unix)]
#[cfg(test)]
mod commit;
#[cfg(unix)]
#[cfg(test)]
mod common;
#[cfg(unix)]
#[cfg(test)]
mod daemon;
#[cfg(unix)]
#[cfg(test)]
mod file;
#[cfg(unix)]
#[cfg(test)]
mod files;
#[cfg(unix)]
#[cfg(test)]
mod folders;
#[cfg(unix)]
#[cfg(test)]
mod groups;
#[cfg(unix)]
#[cfg(test)]
mod hold;
#[cfg(unix)]
#[cfg(test)]
mod hook;
#[cfg(unix)]
#[cfg(test)]
mod keep;
#[cfg(unix)]
#[cfg(test)]
mod language_line;
#[cfg(unix)]
#[cfg(test)]
mod locale;
#[cfg(unix)]
#[cfg(test)]
mod notes;
#[cfg(unix)]
#[cfg(test)]
mod plugins;
#[cfg(unix)]
#[cfg(test)]
#[path = "../support/program.rs"]
mod program;
#[cfg(unix)]
#[cfg(test)]
mod projects;
#[cfg(unix)]
#[cfg(test)]
mod prompt;
#[cfg(unix)]
#[cfg(test)]
mod provenance;
#[cfg(unix)]
#[cfg(test)]
mod pulls;
#[cfg(unix)]
#[cfg(test)]
mod registry;
#[cfg(target_os = "linux")]
#[cfg(test)]
mod remote;
#[cfg(unix)]
#[cfg(test)]
mod resources;
#[cfg(unix)]
#[cfg(test)]
mod review;
#[cfg(unix)]
#[cfg(test)]
mod rules;
#[cfg(unix)]
#[cfg(test)]
mod scripts;
#[cfg(unix)]
#[cfg(test)]
mod servers;
#[cfg(unix)]
#[cfg(test)]
mod sharing;
#[cfg(unix)]
#[cfg(test)]
mod spaces;
#[cfg(unix)]
#[cfg(test)]
mod statusline;
#[cfg(unix)]
#[cfg(test)]
mod terminal;
#[cfg(unix)]
#[cfg(test)]
mod themes;
#[cfg(unix)]
#[cfg(test)]
mod turns;
#[cfg(unix)]
#[cfg(test)]
mod uninstall;
#[cfg(unix)]
#[cfg(test)]
mod upgrade;
#[cfg(unix)]
#[cfg(test)]
mod usage_history;
#[cfg(unix)]
#[cfg(test)]
mod watch;
#[cfg(windows)]
#[cfg(test)]
mod windows;
#[cfg(unix)]
#[cfg(test)]
mod worktree;

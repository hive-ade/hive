//! Which server serves a language (30.2a, spike §6.1; 38.21b): the settings' own servers first
//! (`code.servers`), then the language's plugin's ([`Languages`], those that come with Hive
//! included). A server is found in the project (its `node_modules`, its `.venv`) or on the
//! service's login `PATH`; nothing is installed or downloaded here. Programs and arguments stay
//! separate, never a shell string.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use hive_protocol::{CodeServerInfo, CodeServerSetting, CodeSettings};

use super::languages::Languages;
use crate::plugins::manifest::language::{Language, LanguageServer, PLATFORM, program_of};

/// A server to look for: in the project at `project` (relative; [`PLATFORM`] in it is this
/// machine's, as npm names it: `darwin-arm64`), else `program` on the `PATH` (when `on_path`),
/// started with `args`.
struct Candidate<'l> {
    program: &'l str,
    project: Option<&'l str>,
    /// Whether it is looked for on the `PATH` too: never the server's `project`, whose name
    /// (TypeScript 7's `tsc`) is another program's there.
    on_path: bool,
    args: &'l [String],
    /// Checked by running `--version`, which must succeed (a rustup proxy without the
    /// component fails).
    check: bool,
}

/// The programs that may serve as `server`, in order: the project's own, then those the user
/// may already have.
fn candidates(server: &LanguageServer) -> impl Iterator<Item = Candidate<'_>> {
    let project = server.project.as_deref().map(|path| Candidate {
        program: program_of(path),
        project: Some(path),
        on_path: false,
        args: &server.args,
        check: false,
    });
    let existing = server.existing.iter().map(|existing| Candidate {
        program: &existing.program,
        project: existing.project.as_deref(),
        on_path: true,
        args: &existing.args,
        check: existing.check,
    });
    project.into_iter().chain(existing)
}

/// How long a server's `--version` may take.
const VERSION_TIME: Duration = Duration::from_secs(5);
/// How often a running `--version` is looked at (a loaded machine oversleeps each sleep, so
/// not too often: the count of looks bounds the wait).
const VERSION_POLL: Duration = Duration::from_millis(50);
/// The most bytes of a `--version` read.
const VERSION_LIMIT: u64 = 4096;
/// The longest `--version` line kept.
const VERSION_LINE: usize = 200;

/// [`Languages::reach`] of `languages`.
fn reach<'l>(
    languages: impl Iterator<Item = &'l Language>,
    path: &OsStr,
    home: Option<&Path>,
) -> OsString {
    let folders =
        languages.flat_map(|l| l.server.existing.iter().filter_map(|e| e.folder.as_ref()));
    let folders = folders.filter_map(|folder| Some(home?.join(folder)));
    let all = std::env::split_paths(path).chain(folders);
    // A home with a `:` in its name has none.
    std::env::join_paths(all).unwrap_or_else(|_| path.to_owned())
}

/// The server this computer has of its own for `language`, and whether the `settings` name it
/// (39.12f): theirs, not the plugins' among them, else the first that may serve it on `path` (the
/// login `PATH`) or in its folder of `home`. Only found: no program is run to check it.
pub fn of_this_computer(
    settings: &CodeSettings,
    language: &Language,
    path: &OsStr,
    home: Option<&Path>,
) -> Option<(PathBuf, bool)> {
    let own = (settings.servers.iter()).find(|s| !s.plugin && s.language == language.id);
    if let Some(own) = own {
        return Some((absolute(&own.program, path)?, true));
    }
    let path = reach(std::iter::once(language), path, home);
    let mut there = candidates(&language.server).filter(|candidate| candidate.on_path);
    Some((there.find_map(|c| which(c.program, &path))?, false))
}

/// What serves a file: its language and how to start its server, once found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// The settings' entry it was found from (the user's own or a plugin's, 31.2c); `None` for
    /// a language's plugin ([`Languages`]). A server whose entry is gone from the settings is
    /// never started again.
    pub own: Option<CodeServerSetting>,
}

/// A plugin's language server (31.2c, spike §5.3): its plugin's id and name, and its entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginServer {
    pub plugin: String,
    pub name: String,
    pub server: CodeServerSetting,
}

/// The settings code intelligence uses (31.2c): the user's own `code.servers`, which win, then
/// the plugins' — but for one [`turned_off`].
pub fn view(settings: &CodeSettings, plugins: &[PluginServer]) -> CodeSettings {
    let mut view = settings.clone();
    let theirs = plugins.iter().map(|p| &p.server);
    let theirs = theirs.filter(|s| !turned_off(settings, &s.files));
    view.servers.extend(theirs.map(|s| CodeServerSetting {
        plugin: true,
        ..s.clone()
    }));
    view
}

/// Whether one of a plugin's patterns `files` takes files of a language of Hive's that is off
/// (`code.off`): a plugin never turns on a language the user turned off. A pattern takes them
/// when it matches as an ending (`*.rs`, `*rs`, `*x` for `.tsx`) or names a whole file of that
/// extension (`build.rs`).
pub(super) fn turned_off(settings: &CodeSettings, files: &[String]) -> bool {
    let hive = Languages::default();
    takes_off(hive.iter().map(|l| &l.language), settings, files)
}

/// [`turned_off`], `hive` the languages of Hive's. One with markers shares its files with
/// another, which may be on: it is not looked at.
fn takes_off<'l>(
    mut hive: impl Iterator<Item = &'l Language>,
    settings: &CodeSettings,
    files: &[String],
) -> bool {
    let takes = |pattern: &str, extension: &str| {
        let named = pattern
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext == extension);
        named || matches(pattern, &format!("a.{extension}"))
    };
    hive.any(|l| {
        let mut extensions = l.files.iter().filter_map(|f| f.strip_prefix("*."));
        l.markers.is_empty()
            && settings.off.contains(&l.id)
            && extensions.any(|ext| files.iter().any(|p| takes(p, ext)))
    })
}

/// Whether the file name `name` matches `pattern`: `*.ext` its ending, else the whole name.
pub(super) fn matches(pattern: &str, name: &str) -> bool {
    match pattern.strip_prefix('*') {
        Some(ending) => name.len() > ending.len() && name.ends_with(ending),
        None => pattern == name,
    }
}

/// LSP's `languageId` of the file `path` of `language` (TypeScript's family has four, and Deno's
/// files are of it).
pub fn language_id(language: &str, path: &str) -> String {
    let extension = path.rsplit_once('.').map_or("", |(_, ext)| ext);
    let id = match (language, extension) {
        ("typescript" | "deno", "tsx") => "typescriptreact",
        ("typescript" | "deno", "js" | "mjs" | "cjs") => "javascript",
        ("typescript" | "deno", "jsx") => "javascriptreact",
        ("deno", _) => "typescript",
        (language, _) => language,
    };
    id.to_owned()
}

/// The settings' entry serving `language`, the first (the user's own before the plugins').
pub fn own<'s>(settings: &'s CodeSettings, language: &str) -> Option<&'s CodeServerSetting> {
    settings.servers.iter().find(|s| s.language == language)
}

impl Languages {
    /// `path` (the login `PATH`), then the folders of the user's `home` where the servers of
    /// `language` (`None`: of every one) may be too (Go's `go/bin`): where one is looked for, never
    /// what it is started with.
    pub fn reach(&self, language: Option<&str>, path: &OsStr, home: Option<&Path>) -> OsString {
        let these = (self.iter().map(|l| &l.language))
            .filter(|l| language.is_none_or(|language| l.id == language));
        reach(these, path, home)
    }

    /// The server for `language` in the worktree `root` (without one: on this computer), looked
    /// for in the project and on `path` (the login `PATH`); `None` when none is there. A
    /// program that is to be checked runs only if it `may` (38.21d): else it is as found.
    pub fn look(
        &self,
        settings: &CodeSettings,
        (language, root): (&str, Option<&Path>),
        path: &OsStr,
        may: &dyn Fn(&Path) -> bool,
    ) -> Option<Server> {
        let right = |program: &Path| !may(program) || version(program).is_some();
        self.look_for(settings, (language, root), path, &right)
    }

    /// [`Languages::look`], a program that is to be checked taken when it is `right`.
    pub fn look_for(
        &self,
        settings: &CodeSettings,
        (language, root): (&str, Option<&Path>),
        path: &OsStr,
        right: &dyn Fn(&Path) -> bool,
    ) -> Option<Server> {
        if let Some(own) = own(settings, language) {
            let program = absolute(&own.program, path)?;
            let args = own.args.clone();
            let own = Some(own.clone());
            return Some(Server { program, args, own });
        }
        let server = &self.get(settings, language)?.language.server;
        candidates(server).find_map(|candidate| {
            let in_project = candidate.project.zip(root);
            let in_project =
                in_project.map(|(rel, root)| root.join(rel.replace(PLATFORM, &platform())));
            let on_path = || which(candidate.program, path).filter(|_| candidate.on_path);
            let program = in_project.filter(|p| executable(p)).or_else(on_path)?;
            if candidate.check && !right(&program) {
                return None;
            }
            Some(Server {
                program,
                args: candidate.args.to_vec(),
                own: None,
            })
        })
    }

    /// The program `language`'s server is known by, for "No Rust server: rust-analyzer not
    /// found"; empty for a language with no server.
    pub fn program(&self, settings: &CodeSettings, language: &str) -> String {
        if let Some(own) = own(settings, language) {
            return own.program.clone();
        }
        let server = self.get(settings, language).map(|l| &l.language.server);
        let name = server.map(|server| {
            let first = candidates(server).find(|c| c.on_path);
            first.map_or(&*server.name, |c| c.program)
        });
        name.unwrap_or_default().to_owned()
    }

    /// Every server Settings shows: the settings' own, then the plugins' (31.2c; 38.21b's
    /// languages after them), then Hive's, each found on `path` or not. One program's
    /// `--version` runs once, however many list it.
    pub fn list(
        &self,
        settings: &CodeSettings,
        plugins: &[PluginServer],
        path: &OsStr,
    ) -> Vec<CodeServerInfo> {
        let versions = RefCell::new(HashMap::new());
        let version_of = |program: &PathBuf| {
            let mut known = versions.borrow_mut();
            let version = known
                .entry(program.clone())
                .or_insert_with(|| version(program));
            version.clone()
        };
        let row = |language: &str, program: &str, on_path: bool, note: Option<String>| {
            let found = absolute(program, path).filter(|_| on_path);
            let version = found.as_ref().and_then(version_of);
            info(
                (language, self.name(language)),
                program,
                (found, version),
                note,
            )
        };
        let own = settings.servers.iter();
        let own = own.map(|own| row(&own.language, &own.program, true, None));
        let theirs = plugins.iter().map(|plugin| {
            let server = &plugin.server;
            let shown = row(&server.language, &server.program, true, None);
            from((&plugin.plugin, &plugin.name), shown)
        });
        let known = self.iter().flat_map(|l| {
            candidates(&l.language.server).map(|c| {
                let note = c.project.map(|rel| {
                    let folder = rel.split('/').next().unwrap_or(rel);
                    let when = if c.on_path { "first" } else { "only" };
                    format!("Looked for in each project's {folder} {when}")
                });
                let shown = row(&l.language.id, c.program, c.on_path, note);
                match l.shipped {
                    true => shown,
                    false => from((&l.plugin, &l.plugin_name), shown),
                }
            })
        });
        own.chain(theirs).chain(known).collect()
    }
}

/// `shown` saying which plugin it is of, by its id too: two plugins may have one name.
fn from((id, name): (&str, &str), mut shown: CodeServerInfo) -> CodeServerInfo {
    let from = format!("From the plugin {name} ({id})");
    shown.note = Some(match shown.note {
        Some(note) => format!("{from}. {note}"),
        None => from,
    });
    shown
}

/// This machine's platform as npm names it (`darwin-arm64`, `linux-x64`).
fn platform() -> String {
    let (os, cpu) = (std::env::consts::OS, std::env::consts::ARCH);
    format!("{}-{}", node_name(os), node_name(cpu))
}

/// Rust's names of systems and processors that Node names otherwise.
const NODE_NAMES: &[(&str, &str)] = &[
    ("macos", "darwin"),
    ("windows", "win32"),
    ("aarch64", "arm64"),
    ("x86_64", "x64"),
];

/// `name` (a system's or a processor's) as Node names it.
fn node_name(name: &str) -> &str {
    let known = NODE_NAMES.iter().find(|(rust, _)| *rust == name);
    known.map_or(name, |(_, node)| node)
}

/// `program` as an absolute path: itself when absolute (and executable), else found on `path`.
fn absolute(program: &str, path: &OsStr) -> Option<PathBuf> {
    let given = Path::new(program);
    if given.is_absolute() {
        return executable(given).then(|| given.to_owned());
    }
    which(program, path)
}

/// `name` (one name, no folder) in the first folder of `path` that has it executable.
pub fn which(name: &str, path: &OsStr) -> Option<PathBuf> {
    if name.is_empty() || name.contains('/') {
        return None;
    }
    std::env::split_paths(path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|candidate| executable(candidate))
}

/// A regular file with an execute bit.
fn executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = std::fs::metadata(path);
        meta.is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(windows)]
    {
        path.is_file()
    }
}

/// Whether `program` is in the folder `root`, by its name or by where it leads; one that cannot
/// be told is. A folder that is gone, or not mounted, holds only what is under it by name.
pub(super) fn inside(root: &Path, program: &Path) -> bool {
    let real = |path: &Path| path.canonicalize().ok();
    let root = (root, real(root).unwrap_or_else(|| root.to_owned()));
    program.starts_with(root.0) || real(program).is_none_or(|program| program.starts_with(root.1))
}

/// The first line of `program --version`, run from the home folder (a rustup proxy reads a
/// `rust-toolchain.toml` where it runs), or `None` when it fails or takes too long.
pub fn version(program: &Path) -> Option<String> {
    match check(program) {
        Check::Right(line) => Some(line),
        Check::Wrong | Check::Unsaid => None,
    }
}

/// What a program's `--version` says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    /// It is right: the first line it printed.
    Right(String),
    /// It ran, and failed.
    Wrong,
    /// It did not start, or did not end in time: another time it may.
    Unsaid,
}

/// Runs `program --version`, as [`version`].
pub fn check(program: &Path) -> Check {
    let mut command = Command::new(program);
    command
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let home = std::env::var_os(crate::dirs::HOME).unwrap_or("/".into());
    command.current_dir(home);
    crate::login_path::apply(&mut command);
    let Ok(mut child) = command.spawn() else {
        return Check::Unsaid;
    };
    // Looked at until `VERSION_TIME` is spent: bounded by a count, not a clock.
    let polls = VERSION_TIME.as_millis() / VERSION_POLL.as_millis();
    let mut waited = Ok(None);
    for _ in 0..polls {
        waited = child.try_wait();
        if !matches!(waited, Ok(None)) {
            break;
        }
        std::thread::sleep(VERSION_POLL);
    }
    let Ok(Some(status)) = waited else {
        let _ = child.kill();
        let _ = child.wait();
        return Check::Unsaid;
    };
    match first_line(&mut child).filter(|_| status.success()) {
        Some(line) => Check::Right(line),
        None => Check::Wrong,
    }
}

/// The first line `child`, which ended, printed.
fn first_line(child: &mut Child) -> Option<String> {
    let mut stdout = child.stdout.take()?;
    let bytes = crate::git::read_limited(&mut stdout, VERSION_LIMIT).ok()?;
    let line = String::from_utf8_lossy(&bytes);
    let line = line.lines().next().unwrap_or_default().trim();
    let line = line.chars().filter(|c| !c.is_control());
    Some(line.take(VERSION_LINE).collect())
}

/// The row of `program` of the language `(id, name)`, found or not, with its version.
fn info(
    (language, name): (&str, String),
    program: &str,
    (found, version): (Option<PathBuf>, Option<String>),
    note: Option<String>,
) -> CodeServerInfo {
    let note = note.or_else(|| match (&found, &version) {
        (None, _) => Some("Not found on PATH".to_owned()),
        (Some(_), None) => Some("Its --version failed".to_owned()),
        _ => None,
    });
    CodeServerInfo {
        language: language.to_owned(),
        name,
        program: program.to_owned(),
        path: found.map(|p| p.to_string_lossy().into_owned()),
        version,
        note,
    }
}

/// The `PATH` servers are looked for on: the login one once known, else the service's.
pub fn search_path(login: Option<OsString>) -> OsString {
    login
        .filter(|p| !p.is_empty())
        .or_else(|| std::env::var_os("PATH"))
        .unwrap_or_default()
}

/// What the tests ask of the languages that come with Hive, with no plugin.
#[cfg(test)]
#[cfg(unix)]
fn language(settings: &CodeSettings, path: &str) -> Option<String> {
    Languages::default().pick(settings, Path::new("/"), path)
}

#[cfg(test)]
#[cfg(unix)]
fn name(language: &str) -> String {
    Languages::default().name(language)
}

#[cfg(test)]
#[cfg(unix)]
fn find(settings: &CodeSettings, language: &str, root: &Path, path: &OsStr) -> Option<Server> {
    Languages::default().look(settings, (language, Some(root)), path, &|_| true)
}

#[cfg(test)]
#[cfg(unix)]
fn program(settings: &CodeSettings, language: &str) -> String {
    Languages::default().program(settings, language)
}

#[cfg(test)]
#[cfg(unix)]
fn list(settings: &CodeSettings, plugins: &[PluginServer], path: &OsStr) -> Vec<CodeServerInfo> {
    Languages::default().list(settings, plugins, path)
}

#[cfg(test)]
#[cfg(unix)]
mod tests;

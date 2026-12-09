//! Which language a file is and which server serves it (30.2a, spike §6.1): the settings' own
//! servers first (`code.servers`), then Hive's table. A server is found in the project (its
//! `node_modules`, its `.venv`) or on the service's login `PATH`; Hive never installs or
//! downloads one. Programs and arguments stay separate, never a shell string.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use hive_protocol::{CodeServerInfo, CodeServerSetting, CodeSettings};

/// A language Hive knows a server for.
pub struct Language {
    pub id: &'static str,
    pub name: &'static str,
    extensions: &'static [&'static str],
    /// The servers to look for, in order.
    servers: &'static [Candidate],
}

/// A server to look for: in the project at `project` (relative; `{platform}` is this
/// machine's, as npm names it: `darwin-arm64`), else `program` on the `PATH` (when `on_path`),
/// started with `args`.
struct Candidate {
    program: &'static str,
    project: Option<&'static str>,
    /// Whether it is looked for on the `PATH` too: never TypeScript 7's, whose name `tsc` is
    /// any TypeScript's compiler there.
    on_path: bool,
    args: &'static [&'static str],
    /// Checked by running `--version`, which must succeed (a rustup proxy without the
    /// component fails).
    check: bool,
}

/// TypeScript 7's own server, in the project's `node_modules` (spike §6.1).
const TSC: Candidate = Candidate {
    program: "tsc",
    project: Some("node_modules/@typescript/typescript-{platform}/lib/tsc"),
    on_path: false,
    args: &["--lsp", "--stdio"],
    check: false,
};

pub const LANGUAGES: &[Language] = &[
    Language {
        id: "typescript",
        name: "TypeScript",
        extensions: &["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"],
        servers: &[
            TSC,
            Candidate {
                program: "typescript-language-server",
                project: None,
                on_path: true,
                args: &["--stdio"],
                check: false,
            },
            Candidate {
                program: "vtsls",
                project: None,
                on_path: true,
                args: &["--stdio"],
                check: false,
            },
        ],
    },
    Language {
        id: "rust",
        name: "Rust",
        extensions: &["rs"],
        servers: &[Candidate {
            program: "rust-analyzer",
            project: None,
            on_path: true,
            args: &[],
            check: true,
        }],
    },
    Language {
        id: "python",
        name: "Python",
        extensions: &["py", "pyi"],
        servers: &[
            Candidate {
                program: "basedpyright-langserver",
                project: Some(".venv/bin/basedpyright-langserver"),
                on_path: true,
                args: &["--stdio"],
                check: false,
            },
            Candidate {
                program: "pyright-langserver",
                project: Some(".venv/bin/pyright-langserver"),
                on_path: true,
                args: &["--stdio"],
                check: false,
            },
        ],
    },
    Language {
        id: "go",
        name: "Go",
        extensions: &["go"],
        servers: &[Candidate {
            program: "gopls",
            project: None,
            on_path: true,
            args: &[],
            check: false,
        }],
    },
];

/// How long a server's `--version` may take.
const VERSION_TIME: Duration = Duration::from_secs(5);
/// How often a running `--version` is looked at (a loaded machine oversleeps each sleep, so
/// not too often: the count of looks bounds the wait).
const VERSION_POLL: Duration = Duration::from_millis(50);
/// The most bytes of a `--version` read.
const VERSION_LIMIT: u64 = 4096;
/// The longest `--version` line kept.
const VERSION_LINE: usize = 200;

/// What serves a file: its language and how to start its server, once found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// The settings' entry it was found from (the user's own or a plugin's, 31.2c); `None` for
    /// Hive's table. A server whose entry is gone from the settings is never started again.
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
/// the plugins' — but for one with a pattern that takes files of a language of Hive's that is
/// off (`code.off`): a plugin never turns on a language the user turned off. A pattern takes
/// them when it matches as an ending (`*.rs`, `*rs`, `*x` for `.tsx`) or names a whole file
/// of that extension (`build.rs`).
pub fn view(settings: &CodeSettings, plugins: &[PluginServer]) -> CodeSettings {
    let mut view = settings.clone();
    let takes = |pattern: &str, extension: &str| {
        let named = pattern
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext == extension);
        named || matches(pattern, &format!("a.{extension}"))
    };
    let off = |server: &CodeServerSetting| {
        let languages = LANGUAGES
            .iter()
            .filter(|l| settings.off.iter().any(|o| o == l.id));
        let extensions: Vec<&str> = languages
            .flat_map(|l| l.extensions.iter().copied())
            .collect();
        (server.files.iter()).any(|p| extensions.iter().any(|ext| takes(p, ext)))
    };
    let theirs = plugins.iter().map(|p| &p.server).filter(|s| !off(s));
    view.servers.extend(theirs.cloned());
    view
}

/// The language of the file `path` (its name decides): the settings' first server whose
/// files match it, else Hive's table. `None` for a file of no known language.
pub fn language(settings: &CodeSettings, path: &str) -> Option<String> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let own = (settings.servers.iter()).find(|s| s.files.iter().any(|f| matches(f, name)));
    if let Some(own) = own {
        return Some(own.language.clone());
    }
    let extension = name.rsplit_once('.').map(|(_, ext)| ext)?;
    let known = LANGUAGES.iter().find(|l| l.extensions.contains(&extension));
    known.map(|l| l.id.to_owned())
}

/// Whether the file name `name` matches `pattern`: `*.ext` its ending, else the whole name.
fn matches(pattern: &str, name: &str) -> bool {
    match pattern.strip_prefix('*') {
        Some(ending) => name.len() > ending.len() && name.ends_with(ending),
        None => pattern == name,
    }
}

/// The language's name to show ("Rust"); a settings' language shows its id.
pub fn name(language: &str) -> String {
    let known = LANGUAGES.iter().find(|l| l.id == language);
    known.map_or_else(|| language.to_owned(), |l| l.name.to_owned())
}

/// LSP's `languageId` of the file `path` of `language` (TypeScript's family has four).
pub fn language_id(language: &str, path: &str) -> String {
    let extension = path.rsplit_once('.').map_or("", |(_, ext)| ext);
    let id = match (language, extension) {
        ("typescript", "tsx") => "typescriptreact",
        ("typescript", "js" | "mjs" | "cjs") => "javascript",
        ("typescript", "jsx") => "javascriptreact",
        (language, _) => language,
    };
    id.to_owned()
}

/// The program `language`'s server is known by, for "No Rust server: rust-analyzer not
/// found".
pub fn program(settings: &CodeSettings, language: &str) -> String {
    let own = own(settings, language).map(|s| s.program.clone());
    let known = LANGUAGES.iter().find(|l| l.id == language);
    let first = known
        .and_then(|l| l.servers.iter().find(|c| c.on_path))
        .map(|c| c.program.to_owned());
    own.or(first).unwrap_or_default()
}

/// The settings' entry serving `language`, the first (the user's own before the plugins').
pub fn own<'s>(settings: &'s CodeSettings, language: &str) -> Option<&'s CodeServerSetting> {
    settings.servers.iter().find(|s| s.language == language)
}

/// The server for `language` in the worktree `root`, looked for in the project and on `path`
/// (the login `PATH`); `None` when none is there.
pub fn find(settings: &CodeSettings, language: &str, root: &Path, path: &OsStr) -> Option<Server> {
    if let Some(own) = own(settings, language) {
        let program = absolute(&own.program, path)?;
        let args = own.args.clone();
        let own = Some(own.clone());
        return Some(Server { program, args, own });
    }
    let known = LANGUAGES.iter().find(|l| l.id == language)?;
    known.servers.iter().find_map(|candidate| {
        let in_project = candidate
            .project
            .map(|rel| root.join(rel.replace("{platform}", &platform())));
        let on_path = || which(candidate.program, path).filter(|_| candidate.on_path);
        let program = (in_project.filter(|p| executable(p))).or_else(on_path)?;
        if candidate.check && version(&program).is_none() {
            return None;
        }
        let args = candidate.args.iter().map(|&a| a.to_owned()).collect();
        Some(Server {
            program,
            args,
            own: None,
        })
    })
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

/// The first line of `program --version`, run from the home folder (a rustup proxy reads a
/// `rust-toolchain.toml` where it runs), or `None` when it fails or takes too long.
pub fn version(program: &Path) -> Option<String> {
    let mut command = Command::new(program);
    command
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let home = std::env::var_os(crate::dirs::HOME).unwrap_or("/".into());
    command.current_dir(home);
    crate::login_path::apply(&mut command);
    let mut child = command.spawn().ok()?;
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
        return None;
    };
    let mut stdout = child.stdout.take()?;
    let bytes = crate::git::read_limited(&mut stdout, VERSION_LIMIT).ok()?;
    let line = String::from_utf8_lossy(&bytes);
    let line = line.lines().next().unwrap_or_default().trim();
    let line: String = (line.chars().filter(|c| !c.is_control()))
        .take(VERSION_LINE)
        .collect();
    status.success().then_some(line)
}

/// Every server Settings shows: the settings' own, then the plugins' (31.2c), then Hive's, each
/// found on `path` or not.
pub fn list(
    settings: &CodeSettings,
    plugins: &[PluginServer],
    path: &OsStr,
) -> Vec<CodeServerInfo> {
    let own = settings.servers.iter().map(|own| {
        let found = absolute(&own.program, path);
        info(&own.language, &own.program, found, None)
    });
    let theirs = plugins.iter().map(|plugin| {
        let server = &plugin.server;
        let found = absolute(&server.program, path);
        let mut shown = info(&server.language, &server.program, found, None);
        // By its id too: two plugins may have one name.
        let from = format!("From the plugin {} ({})", plugin.name, plugin.plugin);
        shown.note = Some(match shown.note {
            Some(note) => format!("{from}. {note}"),
            None => from,
        });
        shown
    });
    let known = LANGUAGES.iter().flat_map(|l| {
        l.servers.iter().map(|c| {
            let found = which(c.program, path).filter(|_| c.on_path);
            let note = c.project.map(|rel| {
                let folder = rel.split('/').next().unwrap_or(rel);
                let when = if c.on_path { "first" } else { "only" };
                format!("Looked for in each project's {folder} {when}")
            });
            info(l.id, c.program, found, note)
        })
    });
    own.chain(theirs).chain(known).collect()
}

fn info(
    language: &str,
    program: &str,
    found: Option<PathBuf>,
    note: Option<String>,
) -> CodeServerInfo {
    let version = found.as_deref().and_then(version);
    let note = note.or_else(|| match (&found, &version) {
        (None, _) => Some("Not found on PATH".to_owned()),
        (Some(_), None) => Some("Its --version failed".to_owned()),
        _ => None,
    });
    CodeServerInfo {
        language: language.to_owned(),
        name: name(language),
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

#[cfg(test)]
#[cfg(unix)]
mod tests;

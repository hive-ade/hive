//! A manifest's `languages` (plugin API 1.1, 38.21b, `docs/spike/plugins-languages.md` §4): a
//! language's files, the files that mark its projects, and its server: what it may do
//! (`access`), the programs that may serve it and the archives that hold it (`get`, downloaded
//! by 38.21a). Data only: nothing here starts or downloads anything.
//!
//! A server is native code outside the WebAssembly sandbox, so what a manifest may say depends
//! on where it comes from ([`Origin`], §4.2).

use std::collections::BTreeMap;

use hive_protocol::plugin::Permissions;
use serde_json::{Map, Value as Json};

use super::{NAME_LIMIT, Reader, URL_LIMIT, is_host, is_https, is_program, line, quote};
use crate::settings::{code_args, code_files};

/// The most languages of one plugin, markers of a language, programs a server needs, and
/// programs that may serve it.
pub const LANGUAGE_LIMIT: usize = 8;
pub const MARKER_LIMIT: usize = 8;
pub const NEED_LIMIT: usize = 4;
pub const EXISTING_LIMIT: usize = 8;
/// The most characters of a marker, and of a server's licence.
const MARKER_TEXT_LIMIT: usize = 64;
const LICENSE_LIMIT: usize = 128;
/// The most characters of `server.setup`.
const SETUP_LIMIT: usize = 256;
/// The most bytes of `server.init`, as JSON.
pub const INIT_LIMIT: usize = 4096;
/// The most bytes of a path of `server.project`, `existing[].project` and `get`'s `program`, as
/// the manifest writes it.
const INNER_PATH_LIMIT: usize = 256;
/// The most bytes of an archive (128 MiB) and of what it unpacks to (384 MiB).
pub const SIZE_MAX: u64 = 134_217_728;
pub const UNPACKED_MAX: u64 = 402_653_184;
/// Stands for this machine's platform in a path of the project (`darwin-arm64`), only in Hive's
/// own manifests.
pub const PLATFORM: &str = "{platform}";
/// The `init` option that makes TypeScript run the commands a project's packages declare
/// (spike §3.2): never sent.
const RUNS_COMMANDS: &str = "runExternalCode";

pub(super) const LANGUAGE_KEYS: &[&str] = &["id", "name", "files", "markers", "server"];
pub(super) const SERVER_KEYS: &[&str] = &[
    "name", "version", "license", "home", "team", "args", "access", "needs", "existing", "project",
    "init", "setup", "told", "get",
];
pub(super) const NEED_KEYS: &[&str] = &["program", "name", "url"];
const EXISTING_KEYS: &[&str] = &["program", "args", "project", "folder", "check"];
pub(super) const PLATFORM_KEYS: &[&str] =
    &["darwin-arm64", "darwin-x64", "linux-arm64", "linux-x64"];
pub(super) const GET_KEYS: &[&str] = &["url", "format", "size", "unpacked", "program", "sha256"];

/// Where a manifest comes from, which decides what its `languages` may say (spike §4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Hive's own, inside the program.
    Shipped,
    /// A folder loaded in place by its author (`hive plugin dev`): a `get` names a file
    /// already on this disk.
    Dev,
    /// Hive's signed list (39.12f), where the human read it: it may have its server downloaded
    /// (`get`) and say that it only reads its project (`access`: `read`). Nothing else of Hive's
    /// own: options (`init`), another program's arguments or place (`existing`'s objects), a command
    /// to paste (`setup`) and `told` are for the manifests inside Hive alone.
    Listed,
    /// A folder or a Git repository: no `get`, and every program granted by `process`.
    Outside,
}

/// A language, and the server for its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Language {
    pub id: String,
    pub name: String,
    /// `*.ext` or a file name, as in `code.servers`.
    pub files: Vec<String>,
    /// The files whose folder makes this the language of [`Language::files`] in it and below
    /// (`deno.json`); a language with markers serves no file outside such a folder.
    pub markers: Vec<String>,
    pub server: LanguageServer,
}

/// A language's server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageServer {
    pub name: String,
    /// Its version, licence and page: there whenever [`LanguageServer::get`] is.
    pub version: Option<String>,
    pub license: Option<String>,
    pub home: Option<String>,
    /// The Apple Team ID that signed its Mac program.
    pub team: Option<String>,
    pub args: Vec<String>,
    pub access: Access,
    pub needs: Vec<Need>,
    pub existing: Vec<Existing>,
    /// The program inside the project to prefer, relative to it ([`PLATFORM`] in it, Hive's own
    /// alone, stands for this machine's).
    pub project: Option<String>,
    /// Its `initializationOptions`, only in Hive's own manifests: an option can name a program
    /// to start (rust-analyzer's `cargo.buildScripts.overrideCommand`), which no `process`
    /// grant would show.
    pub init: Option<Map<String, Json>>,
    /// The command that installs it, where Hive downloads none: shown to copy, never run, and
    /// only in Hive's own manifests, since a user would paste it into a terminal.
    pub setup: Option<String>,
    /// Whether the server Hive downloads never looks for the files changed on disk, in the
    /// sandbox or not, so Hive always tells it of them; only in Hive's own manifests.
    pub told: bool,
    /// Where it is downloaded from, by platform.
    pub get: BTreeMap<Platform, Get>,
}

/// What a server may do (spike §4.1): Hive's own sentences say it, chosen by this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// It may run programs and use the network: it needs the project's permission.
    Project,
    /// It works inside the sandbox of §6.4, reading the project alone.
    Read,
}

/// A program the server needs on the login `PATH`, and the page that says how to install it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    pub program: String,
    pub name: String,
    pub url: String,
}

/// A server the user may already have, started with `args`. All but `program` are only Hive's
/// own manifests' to say: from elsewhere the server's `args`, no `project`, no `folder` and no `check`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Existing {
    /// Looked for on the login `PATH`.
    pub program: String,
    /// Looked for in the project first, relative to it.
    pub project: Option<String>,
    /// Where else its publisher's own tool puts it, a folder of the user's home (Go's `go/bin`):
    /// looked in last.
    pub folder: Option<String>,
    pub args: Vec<String>,
    /// Whether its `--version` must succeed (a rustup proxy without the component fails).
    pub check: bool,
}

/// A platform Hive downloads a server for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Platform {
    DarwinArm64,
    DarwinX64,
    LinuxArm64,
    LinuxX64,
}

impl Platform {
    /// [`PLATFORM_KEYS`]' `name`.
    fn named(name: &str) -> Option<Self> {
        match name {
            "darwin-arm64" => Some(Self::DarwinArm64),
            "darwin-x64" => Some(Self::DarwinX64),
            "linux-arm64" => Some(Self::LinuxArm64),
            "linux-x64" => Some(Self::LinuxX64),
            _ => None,
        }
    }
}

/// How an archive is packed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Gz,
    TarGz,
    Zip,
}

/// One platform's archive: what is downloaded, checked and unpacked (38.21a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Get {
    /// `https://…`; a `file:///…` of this disk only from [`Origin::Dev`].
    pub url: String,
    pub format: Format,
    /// The archive's bytes, and those of what it unpacks to.
    pub size: u64,
    pub unpacked: u64,
    /// The program in it, a relative path (the name to give a `gz`'s only file).
    pub program: String,
    /// The archive's SHA-256, 64 lower case hexadecimal digits.
    pub sha256: String,
}

impl Reader {
    /// `languages`, as a manifest from `origin` granted at most `permissions` may write them.
    pub(super) fn languages(
        &mut self,
        value: Option<&Json>,
        origin: Origin,
        permissions: &Permissions,
    ) -> Vec<Language> {
        let languages = self.list("languages", value, LANGUAGE_LIMIT, |read, at, value| {
            read.language(at, value, origin, permissions)
        });
        self.unique("languages", languages.iter().map(|l| l.id.as_str()));
        languages
    }

    /// One language; `None` after a problem.
    fn language(
        &mut self,
        at: &str,
        value: &Json,
        origin: Origin,
        permissions: &Permissions,
    ) -> Option<Language> {
        let map = self.object(at, value)?;
        let before = self.problems.len();
        self.unknown(&format!("{at}."), map, LANGUAGE_KEYS);
        let id = self.id(at, map.get("id"));
        let name = self.required_line(&format!("{at}.name"), map.get("name"), NAME_LIMIT);
        let files = self.texts(&format!("{at}.files"), map.get("files"));
        if let Err(why) = code_files(at, &files) {
            self.problem(why);
        }
        let at_markers = format!("{at}.markers");
        let markers = map.get("markers");
        let markers = self.list(&at_markers, markers, MARKER_LIMIT, |read, item, value| {
            let marker = value.as_str().filter(|name| is_marker(name));
            if marker.is_none() {
                read.problem(format!(
                    "{item} must be a file's name like \"deno.json\", at most {MARKER_TEXT_LIMIT} characters (got {})",
                    quote(value)
                ));
            }
            marker.map(str::to_owned)
        });
        self.unique(&at_markers, markers.iter().map(String::as_str));
        let at_server = format!("{at}.server");
        let Some(server) = map.get("server") else {
            self.problem(format!("{at_server} is missing"));
            return None;
        };
        let server = self.language_server(&at_server, server, origin, permissions)?;
        let language = Language {
            id: id?,
            name,
            files,
            markers,
            server,
        };
        (self.problems.len() == before).then_some(language)
    }

    /// A language's `server`; `None` when its `access` cannot be told.
    fn language_server(
        &mut self,
        at: &str,
        value: &Json,
        origin: Origin,
        permissions: &Permissions,
    ) -> Option<LanguageServer> {
        let map = self.object(at, value)?;
        self.unknown(&format!("{at}."), map, SERVER_KEYS);
        let name = self.required_line(&format!("{at}.name"), map.get("name"), NAME_LIMIT);
        let args = self.args(at, map.get("args"));
        let word = self.word(
            &format!("{at}.access"),
            map.get("access"),
            &["project", "read"],
        );
        let access = match word? {
            "read" => Access::Read,
            _ => Access::Project,
        };
        // It could start without a question (spike §4.2).
        if access == Access::Read && !matches!(origin, Origin::Shipped | Origin::Listed) {
            self.problem(format!(
                "{at}.access: only a server of Hive's list may be \"read\": write \"project\""
            ));
        }
        let project = self.inner(&format!("{at}.project"), map.get("project"), origin);
        let at_existing = format!("{at}.existing");
        let existing = self.list(
            &at_existing,
            map.get("existing"),
            EXISTING_LIMIT,
            |read, at, value| read.existing(at, value, &args, origin),
        );
        self.unique(&at_existing, existing.iter().map(|e| e.program.as_str()));
        let get = self.get(&format!("{at}.get"), map.get("get"), origin);
        // What is downloaded is shown with whose it is.
        let mut said = |key: &str, limit: usize| {
            let at = format!("{at}.{key}");
            match map.get(key) {
                None if get.is_empty() => None,
                value => Some(self.required_line(&at, value, limit)),
            }
        };
        let version = said("version", NAME_LIMIT);
        let license = said("license", LICENSE_LIMIT);
        let home = match map.get("home") {
            None if get.is_empty() => None,
            value => self.page(&format!("{at}.home"), value),
        };
        let team = map.get("team").and_then(|value| {
            let team = value.as_str().filter(|team| is_team(team));
            if team.is_none() {
                self.problem(format!(
                    "{at}.team must be an Apple Team ID, 10 capital letters and digits (got {})",
                    quote(value)
                ));
            }
            team.map(str::to_owned)
        });
        let needs = self.list(
            &format!("{at}.needs"),
            map.get("needs"),
            NEED_LIMIT,
            Self::need,
        );
        let init = map
            .get("init")
            .and_then(|value| self.init(at, value, origin));
        let setup = map
            .get("setup")
            .map(|value| self.required_line(&format!("{at}.setup"), Some(value), SETUP_LIMIT));
        if setup.is_some() && origin != Origin::Shipped {
            self.problem(format!(
                "{at}.setup: only a server that comes with Hive may show a command to run"
            ));
        }
        let told = self.yes(at, "told", map);
        if told && origin != Origin::Shipped {
            self.problem(format!(
                "{at}.told: only a server that comes with Hive is told of changes on disk everywhere"
            ));
        }
        if existing.is_empty() && project.is_none() && get.is_empty() {
            self.problem(format!(
                "{at} needs a program: \"get\", \"existing\" or \"project\""
            ));
        }
        let server = LanguageServer {
            name,
            version,
            license,
            home,
            team,
            args,
            access,
            needs,
            existing,
            project,
            init,
            setup,
            told,
            get,
        };
        if origin != Origin::Shipped {
            for program in server.runs() {
                if !permissions.process.iter().any(|granted| granted == program) {
                    self.problem(format!(
                        "{at}: runs {program}, which \"permissions\": {{\"process\": [...]}} must name"
                    ));
                }
            }
        }
        Some(server)
    }

    /// The array of texts at `at`.
    fn texts(&mut self, at: &str, value: Option<&Json>) -> Vec<String> {
        // Their number is checked with their shape (`code_files`, `code_args`).
        self.list(at, value, usize::MAX, |read, item, value| {
            let text = value.as_str();
            if text.is_none() {
                read.problem(format!("{item} must be a text (got {})", quote(value)));
            }
            text.map(str::to_owned)
        })
    }

    /// The `args` of `at`.
    fn args(&mut self, at: &str, value: Option<&Json>) -> Vec<String> {
        let args = self.texts(&format!("{at}.args"), value);
        if let Err(why) = code_args(at, &args) {
            self.problem(why);
        }
        args
    }

    /// An `https://` page of a public host.
    fn page(&mut self, at: &str, value: Option<&Json>) -> Option<String> {
        let url = value.and_then(Json::as_str).filter(|url| is_page(url));
        if url.is_none() {
            let got = value.map_or_else(|| "nothing".to_owned(), quote);
            self.problem(format!(
                "{at} must be an https:// URL of a public host, at most {URL_LIMIT} characters (got {got})"
            ));
        }
        url.map(str::to_owned)
    }

    /// A program needed: `{program, name, url}`.
    fn need(&mut self, at: &str, value: &Json) -> Option<Need> {
        let map = self.object(at, value)?;
        self.unknown(&format!("{at}."), map, NEED_KEYS);
        let program = self.program(&format!("{at}.program"), map.get("program"));
        let name = self.required_line(&format!("{at}.name"), map.get("name"), NAME_LIMIT);
        let url = self.page(&format!("{at}.url"), map.get("url"));
        Some(Need {
            program: program?,
            name,
            url: url?,
        })
    }

    /// A program's name.
    fn program(&mut self, at: &str, value: Option<&Json>) -> Option<String> {
        let program = value.and_then(Json::as_str).filter(|name| is_program(name));
        if program.is_none() {
            let got = value.map_or_else(|| "nothing".to_owned(), quote);
            self.problem(format!(
                "{at} must be a program's name like \"gopls\", never a path (got {got})"
            ));
        }
        program.map(str::to_owned)
    }

    /// A server already there: its name, started with the server's `args`, or, in Hive's own
    /// manifests alone, `{program, args, project, check}`.
    fn existing(
        &mut self,
        at: &str,
        value: &Json,
        args: &[String],
        origin: Origin,
    ) -> Option<Existing> {
        let map = match value {
            Json::Object(map) if origin == Origin::Shipped => map,
            name => {
                return self.program(at, Some(name)).map(|program| Existing {
                    program,
                    project: None,
                    folder: None,
                    args: args.to_vec(),
                    check: false,
                });
            }
        };
        self.unknown(&format!("{at}."), map, EXISTING_KEYS);
        let program = self.program(&format!("{at}.program"), map.get("program"));
        let project = self.inner(&format!("{at}.project"), map.get("project"), origin);
        let args = match map.get("args") {
            None => args.to_vec(),
            own => self.args(at, own),
        };
        let folder = map.get("folder").and_then(|value| {
            let what = "a folder of the user's home, relative and without \"..\"";
            self.checked(&format!("{at}.folder"), Some(value), is_inner, what)
        });
        let check = self.yes(at, "check", map);
        Some(Existing {
            program: program?,
            project,
            folder,
            args,
            check,
        })
    }

    /// Whether `key` of `map`, at `at`, is true.
    fn yes(&mut self, at: &str, key: &str, map: &Map<String, Json>) -> bool {
        map.get(key).is_some_and(|value| {
            if !value.is_boolean() {
                let got = quote(value);
                self.problem(format!("{at}.{key} must be true or false (got {got})"));
            }
            value == &Json::Bool(true)
        })
    }

    /// A program's path inside the project: relative, no `..`, its last part a program's name;
    /// in Hive's own manifests, [`PLATFORM`] may stand in the parts before.
    fn inner(&mut self, at: &str, value: Option<&Json>, origin: Origin) -> Option<String> {
        let value = value?;
        let plain = |path: &str| match origin {
            Origin::Shipped => is_inner(&path.replace(PLATFORM, "x")),
            _ => is_inner(path),
        };
        let path = value.as_str().filter(|path| {
            path.len() <= INNER_PATH_LIMIT && plain(path) && is_program(program_of(path))
        });
        if path.is_none() {
            self.problem(format!(
                "{at} must be a program's path inside the project, without \"..\" (got {})",
                quote(value)
            ));
        }
        path.map(str::to_owned)
    }

    /// `init`, in Hive's own manifests alone: an object of at most [`INIT_LIMIT`] bytes, without
    /// [`RUNS_COMMANDS`] anywhere.
    fn init(&mut self, at: &str, value: &Json, origin: Origin) -> Option<Map<String, Json>> {
        if origin != Origin::Shipped {
            self.problem(format!(
                "{at}.init: only a server that comes with Hive may be told options: one can name a program to start"
            ));
            return None;
        }
        let map = self.object(&format!("{at}.init"), value)?;
        if value.to_string().len() > INIT_LIMIT {
            self.problem(format!(
                "{at}.init must be at most {INIT_LIMIT} bytes of JSON"
            ));
        }
        if names(value, RUNS_COMMANDS) {
            self.problem(format!(
                "{at}.init: {RUNS_COMMANDS} would let the server run the commands a project's packages name: Hive never sends it"
            ));
        }
        Some(map.clone())
    }

    /// `get`: an archive for each platform named, at least one.
    fn get(&mut self, at: &str, value: Option<&Json>, origin: Origin) -> BTreeMap<Platform, Get> {
        let Some(map) = value.and_then(|value| self.object(at, value)) else {
            return BTreeMap::new();
        };
        if origin == Origin::Outside {
            self.problem(format!(
                "{at}: Only plugins of Hive's list may download a program"
            ));
            return BTreeMap::new();
        }
        self.unknown(&format!("{at}."), map, PLATFORM_KEYS);
        if map.is_empty() {
            self.problem(format!(
                "{at} must name a platform: {}",
                PLATFORM_KEYS.join(", ")
            ));
        }
        let archives = map.iter().filter_map(|(name, value)| {
            let platform = Platform::named(name)?;
            Some((
                platform,
                self.archive(&format!("{at}.{name}"), value, origin)?,
            ))
        });
        archives.collect()
    }

    /// One platform's archive, every key of it required.
    fn archive(&mut self, at: &str, value: &Json, origin: Origin) -> Option<Get> {
        let map = self.object(at, value)?;
        self.unknown(&format!("{at}."), map, GET_KEYS);
        let at_url = format!("{at}.url");
        let url = match origin {
            Origin::Dev => self.checked(
                &at_url,
                map.get("url"),
                is_file_url,
                "file:///<path> of a file already on this disk, each part of letters, digits and . _ + - @, at most 256 characters: only plugins of Hive's list may download a program",
            ),
            _ => self.page(&at_url, map.get("url")),
        };
        let formats = ["gz", "tar.gz", "zip"];
        let format = match self.word(&format!("{at}.format"), map.get("format"), &formats) {
            Some("gz") => Some(Format::Gz),
            Some("zip") => Some(Format::Zip),
            Some(_) => Some(Format::TarGz),
            None => None,
        };
        let size = self.bytes(&format!("{at}.size"), map.get("size"), SIZE_MAX);
        let unpacked = self.bytes(&format!("{at}.unpacked"), map.get("unpacked"), UNPACKED_MAX);
        let program = self.checked(
            &format!("{at}.program"),
            map.get("program"),
            is_inner,
            "the program's path in the archive, relative and without \"..\"",
        );
        let sha256 = self.checked(
            &format!("{at}.sha256"),
            map.get("sha256"),
            is_sha256,
            "64 lower case hexadecimal digits",
        );
        Some(Get {
            url: url?,
            format: format?,
            size: size?,
            unpacked: unpacked?,
            program: program?,
            sha256: sha256?,
        })
    }

    /// The text at `at` that is `right`, or a problem saying it must be `what`.
    fn checked(
        &mut self,
        at: &str,
        value: Option<&Json>,
        right: fn(&str) -> bool,
        what: &str,
    ) -> Option<String> {
        let text = value.and_then(Json::as_str).filter(|text| right(text));
        if text.is_none() {
            let got = value.map_or_else(|| "nothing".to_owned(), quote);
            self.problem(format!("{at} must be {what} (got {got})"));
        }
        text.map(str::to_owned)
    }

    /// A number of bytes from 1 to `most`.
    fn bytes(&mut self, at: &str, value: Option<&Json>, most: u64) -> Option<u64> {
        let bytes = value
            .and_then(Json::as_u64)
            .filter(|bytes| (1..=most).contains(bytes));
        if bytes.is_none() {
            let got = value.map_or_else(|| "nothing".to_owned(), quote);
            self.problem(format!(
                "{at} must be a number of bytes from 1 to {most} (got {got})"
            ));
        }
        bytes
    }
}

impl LanguageServer {
    /// The names of this machine's programs it may start: those the user may already have, and
    /// the project's own.
    fn runs(&self) -> impl Iterator<Item = &str> {
        let project = self.project.as_deref().map(program_of);
        self.existing.iter().flat_map(Existing::runs).chain(project)
    }

    /// Only the programs `granted` names stay ([`LanguageServer::runs`]).
    pub fn keep(&mut self, granted: &[String]) {
        let named = |program: &str| granted.iter().any(|name| name == program);
        self.existing.retain(|existing| existing.runs().all(named));
        self.project.take_if(|path| !named(program_of(path)));
    }

    /// Whether a program of this machine may serve it.
    pub fn is_here(&self) -> bool {
        self.runs().next().is_some()
    }
}

impl Existing {
    /// The names it may start: on the `PATH`, and in the project.
    fn runs(&self) -> impl Iterator<Item = &str> {
        let project = self.project.as_deref().map(program_of);
        std::iter::once(self.program.as_str()).chain(project)
    }
}

/// The program's name in the path `path` of a project: its last part.
pub fn program_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// A marker: one file's name, no pattern, nothing invisible.
fn is_marker(name: &str) -> bool {
    line(name, MARKER_TEXT_LIMIT).as_deref() == Some(name)
        && !name.contains(['/', '\\', '*'])
        && !matches!(name, "." | "..")
}

/// A relative path inside a folder: plain parts between `/`, none empty, `.` or `..`, at most
/// [`INNER_PATH_LIMIT`] bytes.
fn is_inner(path: &str) -> bool {
    let part = |part: &str| {
        !matches!(part, "" | "." | "..")
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._+-@".contains(&b))
    };
    path.len() <= INNER_PATH_LIMIT && path.split('/').all(part)
}

/// An `https://` URL of plain characters whose host is a public name ([`is_host`]): no user,
/// port, address or `*.` (a permission's pattern), so what is shown is where it goes.
fn is_page(url: &str) -> bool {
    let rest = url.strip_prefix("https://").unwrap_or_default();
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    is_https(url)
        && url.bytes().all(|b| b.is_ascii_graphic())
        && is_host(host)
        && !host.starts_with('*')
}

/// A `file:///<absolute path>` of plain parts.
fn is_file_url(url: &str) -> bool {
    url.strip_prefix("file:///").is_some_and(is_inner)
}

/// 64 lower case hexadecimal digits.
fn is_sha256(text: &str) -> bool {
    text.len() == 64 && (text.bytes()).all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// 10 capital letters and digits.
fn is_team(text: &str) -> bool {
    text.len() == 10 && (text.bytes()).all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// Whether a key of `value`, at any depth, is `key`, in any case.
fn names(value: &Json, key: &str) -> bool {
    match value {
        Json::Object(map) => map
            .iter()
            .any(|(name, value)| name.eq_ignore_ascii_case(key) || names(value, key)),
        Json::Array(items) => items.iter().any(|item| names(item, key)),
        _ => false,
    }
}

#[cfg(test)]
mod tests;

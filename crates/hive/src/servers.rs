//! The language servers Hive downloads (38.21a, `docs/spike/plugins-languages.md` §6): only by a
//! click, only the exact file a [`Pin`] names, kept in `~/.hive/servers` ([`store`]).
//!
//! The service does no network: a one-shot child, `hive-plugins fetch`, downloads the archive
//! and unpacks it with [`archive::unpack`] into a hidden folder ([`fetch`] runs it and says how
//! far it is). Then its publisher's signature is checked, where there is one ([`publisher`]),
//! and the folder is renamed into place.
//!
//! A [`Download`] can only be made by its checks: the type itself says that the address is one
//! Hive downloads from, that the sizes are within the limits and that the paths stay inside the
//! folder. No check can be skipped.
//!
//! The macOS app carries TypeScript's archives (38.21c, §4.3), the very files its pin names:
//! `hive-plugins unpack` checks and unpacks one as `fetch` does what it downloaded, with no
//! network, the first time the server is needed ([`fetch::Servers::need`]).
//!
//! What may be downloaded is the list of [`Pin`]s given to [`fetch::Servers::new`]: today
//! [`pins`], data inside Hive. Hive's signed list (39.12) gives them from there.

pub mod archive;
pub mod fetch;
pub mod publisher;
pub mod store;

use std::collections::BTreeMap;
use std::sync::LazyLock;

use hive_protocol::servers::{ServerFailure, ServerFailureKind};
use serde::{Deserialize, Serialize};

/// The most bytes of an archive (128 MiB).
pub const SIZE_LIMIT: u64 = 128 << 20;
/// The most bytes it unpacks to (384 MiB).
pub const UNPACKED_LIMIT: u64 = 384 << 20;
/// The most characters of a download's address.
pub const URL_LIMIT: usize = 512;
/// The hosts a download, and each of its redirects, may be on: npm's registry, GitHub, and the
/// host GitHub sends a release's files from. Only the first two may be named by a [`Get`].
pub const HOSTS: [&str; 3] = [
    "registry.npmjs.org",
    "github.com",
    "release-assets.githubusercontent.com",
];

/// A kind of computer a server is built for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Platform {
    DarwinArm64,
    DarwinX64,
    LinuxArm64,
    LinuxX64,
}

impl Platform {
    /// The platform of the system `os` on `arch` (as `std::env::consts` names them).
    pub fn of(os: &str, arch: &str) -> Option<Self> {
        match (os, arch) {
            ("macos", "aarch64") => Some(Self::DarwinArm64),
            ("macos", "x86_64") => Some(Self::DarwinX64),
            ("linux", "aarch64") => Some(Self::LinuxArm64),
            ("linux", "x86_64") => Some(Self::LinuxX64),
            _ => None,
        }
    }

    /// This computer's.
    pub fn here() -> Option<Self> {
        Self::of(std::env::consts::OS, std::env::consts::ARCH)
    }

    /// Its name in a pin and in the store.
    pub fn name(self) -> &'static str {
        match self {
            Self::DarwinArm64 => "darwin-arm64",
            Self::DarwinX64 => "darwin-x64",
            Self::LinuxArm64 => "linux-arm64",
            Self::LinuxX64 => "linux-x64",
        }
    }

    /// Whether it is a Mac, whose programs carry their publisher's signature.
    pub fn mac(self) -> bool {
        matches!(self, Self::DarwinArm64 | Self::DarwinX64)
    }
}

/// How a server is packed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    /// One file, the program.
    #[serde(rename = "gz")]
    Gz,
    #[serde(rename = "tar.gz")]
    TarGz,
    #[serde(rename = "zip")]
    Zip,
}

impl Format {
    pub const ALL: [(&str, Self); 3] = [
        ("gz", Self::Gz),
        ("tar.gz", Self::TarGz),
        ("zip", Self::Zip),
    ];

    /// The format `name` names.
    pub fn named(name: &str) -> Option<Self> {
        let found = Self::ALL.iter().find(|(known, _)| *known == name);
        found.map(|(_, format)| *format)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Gz => "gz",
            Self::TarGz => "tar.gz",
            Self::Zip => "zip",
        }
    }
}

/// A download as a manifest's `get` writes it for one platform (spike §4.1), not checked yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Get {
    pub url: String,
    pub format: Format,
    /// The archive's bytes, exactly.
    pub size: u64,
    /// The most bytes of the files in it.
    pub unpacked: u64,
    /// The archive's SHA-256, 64 lower-case hex digits.
    pub sha256: String,
    /// The program's path in it (for `gz`, the name it gets).
    pub program: String,
    /// The Apple Team ID that must have signed the program (a Mac's only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
}

/// A [`Get`] that passed every check: the only thing Hive downloads or unpacks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Get", into = "Get")]
pub struct Download(Get);

impl TryFrom<Get> for Download {
    type Error = String;

    fn try_from(get: Get) -> Result<Self, String> {
        address(&get.url)?;
        if !(1..=SIZE_LIMIT).contains(&get.size) {
            return Err(format!("size: 1 to {SIZE_LIMIT} bytes"));
        }
        if !(1..=UNPACKED_LIMIT).contains(&get.unpacked) {
            return Err(format!("unpacked: 1 to {UNPACKED_LIMIT} bytes"));
        }
        let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        if get.sha256.len() != 64 || !get.sha256.bytes().all(hex) {
            return Err("sha256: 64 lower-case hex digits".to_owned());
        }
        archive::path(get.program.as_bytes()).map_err(|why| format!("program: {why}"))?;
        if get.format == Format::Gz && get.program.contains('/') {
            return Err("program: one name, for gz".to_owned());
        }
        if !get.team.as_deref().is_none_or(is_team) {
            return Err("team: 10 capital letters and digits".to_owned());
        }
        Ok(Self(get))
    }
}

impl From<Download> for Get {
    fn from(download: Download) -> Self {
        download.0
    }
}

impl std::ops::Deref for Download {
    type Target = Get;

    fn deref(&self) -> &Get {
        &self.0
    }
}

impl Download {
    /// What `hive-plugins fetch` is given after the folder to work in: separate arguments, the
    /// address last, after `--`. The team stays with the service, which checks it.
    pub fn args(&self) -> [String; 7] {
        let get = &self.0;
        [
            get.format.name().to_owned(),
            get.size.to_string(),
            get.sha256.clone(),
            get.unpacked.to_string(),
            get.program.clone(),
            "--".to_owned(),
            get.url.clone(),
        ]
    }

    /// The download [`Download::args`] wrote, checked again.
    pub fn from_args(args: &[&str]) -> Result<Self, String> {
        let [format, size, sha256, unpacked, program, "--", url] = args else {
            return Err("not a download".to_owned());
        };
        let number = |text: &str| text.parse::<u64>().map_err(|e| format!("{text}: {e}"));
        Self::try_from(Get {
            url: (*url).to_owned(),
            format: Format::named(format).ok_or("not a format")?,
            size: number(size)?,
            unpacked: number(unpacked)?,
            sha256: (*sha256).to_owned(),
            program: (*program).to_owned(),
            team: None,
        })
    }

    /// Its folder's name in the store, on `platform`.
    fn folder(&self, platform: Platform) -> String {
        // 64 ASCII digits, checked.
        format!("{}-{:.12}", platform.name(), self.0.sha256)
    }
}

/// An Apple Team ID.
fn is_team(team: &str) -> bool {
    let known = |b: u8| b.is_ascii_uppercase() || b.is_ascii_digit();
    team.len() == 10 && team.bytes().all(known)
}

/// Why `url` is not one Hive downloads from: `https`, a file of npm's registry or of a GitHub
/// release, with nothing in it that a program could read as something else (a user, a port, a
/// query, an escape, a `..`).
fn address(url: &str) -> Result<(), String> {
    let refused = Err("url: a file of registry.npmjs.org or of a github.com release".to_owned());
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~+@/".contains(&b);
    let Some(rest) = url.strip_prefix("https://") else {
        return refused;
    };
    if url.len() > URL_LIMIT || !rest.bytes().all(plain) {
        return refused;
    }
    let parts: Vec<&str> = rest.split('/').collect();
    let whole = parts.iter().all(|part| !matches!(*part, "" | "." | ".."));
    let known = matches!(
        parts.as_slice(),
        ["registry.npmjs.org", _, ..] | ["github.com", _, _, "releases", "download", _, _]
    );
    match whole && known {
        true => Ok(()),
        false => refused,
    }
}

/// A server Hive may download: of which plugin, which version, and its archive for each platform
/// there is a build for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    /// The plugin's id: one server for each.
    pub plugin: String,
    /// The server's name.
    pub name: String,
    pub version: String,
    pub get: BTreeMap<Platform, Download>,
}

/// The pins inside Hive. Each value was taken from the archive itself (2026-12-28).
pub fn pins() -> Vec<Pin> {
    // Checked by a test: it always parses.
    serde_json::from_str(include_str!("servers/pins.json")).unwrap_or_default()
}

/// The plugins whose servers they are, which no other author's plugin may be named as.
pub fn pinned() -> &'static [String] {
    static PINNED: LazyLock<Vec<String>> =
        LazyLock::new(|| pins().into_iter().map(|pin| pin.plugin).collect());
    &PINNED
}

/// A failure of `kind`.
pub fn failure(kind: ServerFailureKind, message: impl Into<String>) -> ServerFailure {
    ServerFailure {
        kind,
        message: message.into(),
    }
}

/// What `hive-plugins fetch` says on its output, one JSON line each: how far it is, then once
/// how it ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Said {
    /// The bytes that arrived.
    Received(u64),
    /// Checked and unpacked: the bytes of its files.
    Unpacked(u64),
    Failed(ServerFailure),
}

/// Whether the version `is` is older than `than`, both numbers with `.` or `-` between them
/// (`7.1.2`, `2026-12-21`); not when either is anything else.
fn older(is: &str, than: &str) -> bool {
    let numbers = |version: &str| -> Option<Vec<u64>> {
        (version.split(['.', '-']).map(|part| part.parse().ok())).collect()
    };
    (numbers(is).zip(numbers(than))).is_some_and(|(is, than)| is < than)
}

/// The archive in the folder `hive-plugins fetch` is given, and the folder it unpacks it into.
pub const ARCHIVE: &str = "archive";
pub const FILES: &str = "files";

#[cfg(test)]
mod tests;

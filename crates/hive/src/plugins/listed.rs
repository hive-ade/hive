//! Hive's signed list of plugins (39.12f, `docs/spike/plugins-languages.md` §5): the public file
//! `index.json` of `hive-ade/plugins`, which only names plugins the human merged there.
//!
//! - **Its first line** is a signature of every byte after it, by one of [`keys::KEYS`]; the rest is
//!   JSON. [`List::read`] checks the signature before it looks at anything else, and is the only way
//!   a file becomes a [`List`]; the copy that comes with Hive ([`List::carried`]) is part of the
//!   signed app itself.
//! - **An entry** holds its plugin's whole manifest, as the very bytes of its file: what a page shows
//!   is worked out here from it, never in its author's words, and what is installed must be it.
//! - **One that is not right**, or needs a newer Hive, is listed with why and never installed; it
//!   may still be withdrawn. Two that share an id, or a name that looks the same, refuse the list.
//! - **One of Hive's own languages** whose entry is meant for another version of Hive is what this
//!   Hive carries: its own manifest, and the server it names.
//! - **When it is read** and what is kept on disk is [`lists`]'; what an app is told, [`shown`]'s.

pub mod keys;
pub mod lists;
pub mod shown;

use std::collections::BTreeMap;
use std::fmt;

use hive_protocol::plugin::PluginSource;
use hive_protocol::plugin::list::{ListedKind, WITHDRAWN_VERSION, WITHDRAWN_VERSIONS};
use serde::Deserialize;
use serde_json::Value as Json;
use sha2::{Digest, Sha256};

use super::install::{git_url, is_tag};
use super::manifest::language::{self, Access};
use super::manifest::{self, Manifest, Origin};
use super::{clip, is_id, shipped};
use crate::servers::{Download, Format, Get, Pin, Platform};

/// Where the list is: the branch `list` of the repository holds nothing but this file, put there by
/// the job that runs after the one that signs it. In code: no setting changes it.
pub const URL: &str = "https://raw.githubusercontent.com/hive-ade/plugins/list/index.json";
/// The most bytes of the file (2 MiB), its signature too.
pub const LIMIT: usize = 2 << 20;
/// The most plugins it names, those withdrawn too.
pub const ENTRIES: usize = 512;
/// The only shape of it this Hive reads (`"schema": 1`).
const SCHEMA: u64 = 1;
/// The highest serial: the whole numbers an app shows exactly.
const SERIAL_MAX: u64 = (1 << 53) - 1;
/// The most characters of a version's line of notes, and of why a plugin was withdrawn.
const NOTES_LIMIT: usize = 200;
const REASON_LIMIT: usize = 300;
/// A list older than this is said to be.
pub const OLD_DAYS: i64 = 14;

/// Why a file is not used as the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// This Hive has no key to check it with: no list is ever right.
    NoKey,
    /// Not signed, or by another key, or another kind of signature, or changed since.
    Unsigned,
    TooLarge,
    /// Its serial is lower than the one Hive has.
    Older {
        has: u64,
        got: u64,
    },
    /// The serial of the one Hive has, but not the same list.
    Changed(u64),
    /// Signed, but not a list: why.
    Broken(String),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoKey => write!(
                f,
                "This Hive has no key to check the list with, so it uses none"
            ),
            Self::Unsigned => write!(f, "The new list is not signed by Hive, so it was not used"),
            Self::TooLarge => write!(
                f,
                "The new list is larger than {LIMIT} bytes, so it was not used"
            ),
            Self::Older { has, got } => write!(
                f,
                "The new list is older than the one Hive has ({got}, not {has}), so it was not used"
            ),
            Self::Changed(serial) => write!(
                f,
                "The new list is not the one Hive has, but has its number ({serial}), so it was not used"
            ),
            Self::Broken(why) => write!(f, "The new list is not right, so it was not used: {why}"),
        }
    }
}

/// Checks a list's signature, its first line, against its body.
pub type Check = fn(&str, &[u8]) -> Result<(), Refused>;

/// Where a listed plugin's files are.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Source {
    /// Its `https://` Git address, as `git clone` takes it.
    pub url: String,
    pub tag: String,
    /// The commit that tag must be.
    pub commit: String,
}

/// Which versions of a plugin were withdrawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Versions {
    All,
    These(Vec<String>),
}

/// A plugin taken back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Withdrawn {
    /// The day (`2026-12-30`).
    pub date: String,
    pub reason: String,
    pub versions: Versions,
}

impl Withdrawn {
    /// Whether `version` was.
    pub fn covers(&self, version: &str) -> bool {
        match &self.versions {
            Versions::All => true,
            Versions::These(versions) => versions.iter().any(|v| v == version),
        }
    }

    /// Why, in Hive's words then the list's.
    pub fn says(&self) -> String {
        format!(
            "Withdrawn from Hive's list on {}: {}",
            self.date, self.reason
        )
    }
}

/// One plugin of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: String,
    pub kind: ListedKind,
    /// The day it was added.
    pub added: String,
    /// One line about this version.
    pub notes: String,
    /// The bytes of its `hive-plugin.json`.
    pub text: String,
    /// Where its files are; `None` for one that has none but its manifest.
    pub source: Option<Source>,
    pub withdrawn: Option<Withdrawn>,
    /// Its manifest, or why this Hive cannot install it.
    pub manifest: Result<Manifest, String>,
    /// Its server as Hive downloads it, when it has one.
    pub pin: Option<Pin>,
    /// Whether both are this Hive's own, the entry being for another version of it.
    pub carried: bool,
}

impl Entry {
    /// Whether it is one of the plugins that come with Hive.
    pub fn shipped(&self) -> bool {
        shipped::ids().contains(&self.id)
    }

    /// The name of what a page showed of it: a click on Install gives it back, and another one
    /// (another version, permission, address, anything) is not what the user saw.
    pub fn digest(&self) -> String {
        let mut hash = Sha256::new();
        let source = self.source.as_ref();
        let source = source.map_or(["", "", ""], |s| [&s.url, &s.tag, &s.commit]);
        for part in [&self.id, &self.text, source[0], source[1], source[2]] {
            hash.update((part.len() as u64).to_be_bytes());
            hash.update(part.as_bytes());
        }
        let digest = hash.finalize();
        digest[..16].iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// The list, checked.
#[derive(Debug, Clone, PartialEq)]
pub struct List {
    pub serial: u64,
    /// The day it was made.
    pub made: String,
    entries: Vec<Entry>,
}

/// The file as written.
#[derive(Deserialize)]
struct File {
    schema: u64,
    serial: u64,
    made: String,
    plugins: Vec<Written>,
}

/// A plugin as written. A key this Hive does not know is left aside, so a newer list is still read;
/// the repository's own check refuses one.
#[derive(Deserialize)]
struct Written {
    id: String,
    kind: ListedKind,
    added: String,
    #[serde(default)]
    notes: String,
    manifest: String,
    #[serde(default)]
    source: Option<Source>,
    #[serde(default)]
    withdrawn: Option<WrittenWithdrawn>,
}

#[derive(Deserialize)]
struct WrittenWithdrawn {
    date: String,
    reason: String,
    versions: Json,
}

/// What came with this Hive, the list's body alone.
const CARRIED: &str = include_str!("listed/carried.json");

impl List {
    /// The list `file` holds, its signature checked by `check` first.
    pub fn read(file: &[u8], check: Check) -> Result<Self, Refused> {
        if file.len() > LIMIT {
            return Err(Refused::TooLarge);
        }
        let end = file.iter().position(|b| *b == b'\n');
        let (first, rest) = file.split_at(end.ok_or(Refused::Unsigned)?);
        let signature = std::str::from_utf8(first).map_err(|_| Refused::Unsigned)?;
        let body = &rest[1..];
        check(signature, body)?;
        Self::parse(body)
    }

    /// The copy inside Hive: what it knows before it reads any. Empty never: a test reads it.
    pub fn carried() -> Self {
        Self::parse(CARRIED.as_bytes()).unwrap_or(Self {
            serial: 0,
            made: String::new(),
            entries: Vec::new(),
        })
    }

    /// The list a repository is about to sign (`hive plugin check --listed`): only to say what is
    /// wrong with it, never to install from.
    pub fn unsigned(body: &[u8]) -> Result<Self, Refused> {
        // As large as the file with its signature may be.
        if body.len() > LIMIT - keys::SIGNATURE - 1 {
            return Err(Refused::TooLarge);
        }
        Self::parse(body)
    }

    /// The list of `body`, whose signature was checked.
    fn parse(body: &[u8]) -> Result<Self, Refused> {
        let broken = |why: String| Err(Refused::Broken(why));
        let file: File = match serde_json::from_slice(body) {
            Ok(file) => file,
            Err(e) => return broken(clip(&e.to_string())),
        };
        if file.schema != SCHEMA {
            return broken("it needs a newer Hive".into());
        }
        if !(1..=SERIAL_MAX).contains(&file.serial) {
            return broken("it has no number".into());
        }
        if day(&file.made).is_none() {
            return broken("it has no date".into());
        }
        if file.plugins.len() > ENTRIES {
            return broken(format!("it names more than {ENTRIES} plugins"));
        }
        let mut entries = Vec::new();
        for written in file.plugins {
            match entry(written) {
                Ok(entry) => entries.push(entry),
                Err(why) => return broken(why),
            }
        }
        if let Some(why) = alike(&entries) {
            return broken(why);
        }
        Ok(Self {
            serial: file.serial,
            made: file.made,
            entries,
        })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The plugin `id`.
    pub fn find(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// Whether it was made more than [`OLD_DAYS`] days before `today` (days since 1970).
    pub fn old(&self, today: i64) -> bool {
        day(&self.made).is_none_or(|made| today - made > OLD_DAYS)
    }

    /// Why the plugin `id` at `version` from `source` was withdrawn: one the list installed
    /// (`listed`), whatever address it has for it since, or one from that Git address, however it
    /// is written. One from anywhere else is not the list's to speak of.
    pub fn withdrawn(
        &self,
        id: &str,
        version: &str,
        (source, listed): (&PluginSource, bool),
    ) -> Option<&Withdrawn> {
        let entry = self.find(id)?;
        let theirs = listed || entry.at(source);
        let withdrawn = entry.withdrawn.as_ref().filter(|_| theirs)?;
        withdrawn.covers(version).then_some(withdrawn)
    }

    /// Why version `version` of the server Hive downloads for the plugin `id` was withdrawn.
    pub fn withdrawn_server(&self, id: &str, version: &str) -> Option<&Withdrawn> {
        let withdrawn = self.find(id)?.withdrawn.as_ref()?;
        withdrawn.covers(version).then_some(withdrawn)
    }
}

impl Entry {
    /// Whether `url` is its repository.
    pub fn of(&self, url: &str) -> bool {
        let source = self.source.as_ref();
        source.is_some_and(|source| repository(&source.url) == repository(url))
    }

    /// Whether a plugin from `from` is its: from the list, or its repository.
    pub fn at(&self, from: &PluginSource) -> bool {
        match from {
            PluginSource::List {} => true,
            PluginSource::Git { url, .. } => self.of(url),
            _ => false,
        }
    }
}

/// A Git address as the one repository it is: in any case, with or without `.git`, a port, `www.`, a
/// last `/`, a doubled one, a `.` or `..` folder, a query, or an escape for a letter.
fn repository(url: &str) -> String {
    let url = unescaped(url).to_lowercase();
    let url = url.split(['?', '#']).next().unwrap_or_default();
    let url = url.strip_prefix("https://").unwrap_or(url);
    let (host, rest) = url.split_once('/').unwrap_or((url, ""));
    let host = host.strip_suffix(":443").unwrap_or(host);
    let host = host.strip_prefix("www.").unwrap_or(host);
    let host = host.strip_suffix('.').unwrap_or(host);
    let mut parts = Vec::new();
    for part in rest.split('/') {
        match part {
            "" | "." => {}
            // As the program that asks for it does: never above the host.
            ".." => drop(parts.pop()),
            part => parts.push(part),
        }
    }
    let path = parts.join("/");
    let path = path.strip_suffix(".git").unwrap_or(&path);
    format!("{host}/{path}")
}

/// `text` with each `%41` as its character, once.
fn unescaped(text: &str) -> String {
    let mut parts = text.split('%');
    let mut out: Vec<u8> = parts.next().unwrap_or_default().into();
    for part in parts {
        let byte = part
            .get(..2)
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match byte {
            Some(byte) => {
                out.push(byte);
                out.extend(&part.as_bytes()[2..]);
            }
            None => {
                out.push(b'%');
                out.extend(part.as_bytes());
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The entry `written`; why the list with it is not one.
fn entry(written: Written) -> Result<Entry, String> {
    let id = written.id;
    if !is_id(&id) {
        return Err(format!("{:?} is not a plugin's id", clip(&id)));
    }
    if day(&written.added).is_none() {
        return Err(format!("{id} has no date"));
    }
    let withdrawn = match written.withdrawn {
        Some(written) => Some(withdrawn(written).map_err(|why| format!("{id}: withdrawn {why}"))?),
        None => None,
    };
    let source = written.source;
    let made = installable(&id, &written.manifest, source.as_ref());
    // For another version of Hive: this one has its own.
    let own = made
        .as_ref()
        .is_err_and(|why| why == NEWER)
        .then(|| own(&id));
    let own = own.flatten();
    let carried = own.is_some();
    let (manifest, pin) = match own.map_or(made, Ok) {
        Ok((manifest, pin)) => (Ok(manifest), pin),
        Err(why) => (Err(why), None),
    };
    Ok(Entry {
        id,
        kind: written.kind,
        added: written.added,
        // Of the version of that Hive.
        notes: match carried {
            true => String::new(),
            false => crate::adapter::clip(&written.notes, NOTES_LIMIT),
        },
        text: written.manifest,
        source,
        withdrawn,
        manifest,
        pin,
        carried,
    })
}

/// The plugin `id` of those that come with Hive, and the server this Hive downloads for it.
fn own(id: &str) -> Option<(Manifest, Option<Pin>)> {
    let own = shipped::manifests().find(|own| own.id == id)?;
    let pin = crate::servers::pins()
        .into_iter()
        .find(|pin| pin.plugin == id);
    Some((own, pin))
}

/// The withdrawal `written`. Its versions are said, never left out: none at all is a mistake.
fn withdrawn(written: WrittenWithdrawn) -> Result<Withdrawn, &'static str> {
    if day(&written.date).is_none() {
        return Err("has no date");
    }
    let versions = match written.versions {
        Json::String(all) if all == "all" => Versions::All,
        Json::Array(named) if (1..=WITHDRAWN_VERSIONS).contains(&named.len()) => {
            let named = named.into_iter().map(|version| match version {
                Json::String(version) if (1..=WITHDRAWN_VERSION).contains(&version.len()) => {
                    Ok(version)
                }
                _ => Err("names what is no version"),
            });
            Versions::These(named.collect::<Result<_, _>>()?)
        }
        _ => return Err("does not say which versions: \"all\", or a list of them"),
    };
    Ok(Withdrawn {
        date: written.date,
        reason: crate::adapter::clip(&written.reason, REASON_LIMIT),
        versions,
    })
}

/// The manifest `text` of the listed plugin `id`, whose files are at `source`, and its server to
/// download; or why this Hive cannot install it.
fn installable(
    id: &str,
    text: &str,
    source: Option<&Source>,
) -> Result<(Manifest, Option<Pin>), String> {
    let own = shipped::manifests().find(|own| own.id == id);
    let origin = match own {
        Some(_) => Origin::Shipped,
        None => Origin::Listed,
    };
    if text.len() as u64 > super::MANIFEST_LIMIT {
        return Err("Its manifest is too large".into());
    }
    let (read, problems) = manifest::parse_from(text.as_bytes(), origin);
    let Some(read) = read.filter(|_| problems.is_empty()) else {
        let why = problems.first().cloned().unwrap_or_default();
        return Err(match newer(text) {
            true => NEWER.into(),
            false => format!("Its entry is not right: {why}"),
        });
    };
    if read.id != id {
        return Err(format!(
            "Its entry is not right: its manifest is {}'s",
            read.id
        ));
    }
    if !read.name.chars().all(|c| c == ' ' || c.is_ascii_graphic()) {
        return Err(
            "Its entry is not right: its name has letters that can look like others".into(),
        );
    }
    if let Some(source) = source {
        git_url(&source.url).map_err(|why| format!("Its entry is not right: {why}"))?;
        let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        if !is_tag(&source.tag) || source.commit.len() != 40 || !source.commit.bytes().all(hex) {
            return Err("Its entry is not right: its source needs a tag and a commit".into());
        }
    }
    let files = read.has_logic() || !read.grammars.is_empty() || !read.themes.is_empty();
    if files && source.is_none() {
        return Err("Its entry is not right: it has files, and no address for them".into());
    }
    let pin = pin(&read).map_err(|why| format!("Its entry is not right: {why}"))?;
    match own {
        // Hive's own manifest is what runs: only the server it names may be another.
        Some(own) if runs(&own) != runs(&read) || source.is_some() => Err(NEWER.into()),
        _ => Ok((read, pin)),
    }
}

/// Why an entry this Hive does not understand is not installed.
const NEWER: &str = "It needs a newer Hive";

/// Whether the manifest `text` is of a newer plugin API, or schema, than this Hive's.
fn newer(text: &str) -> bool {
    let json: Json = serde_json::from_str(text).unwrap_or_default();
    let api = json.get("api").and_then(Json::as_str).unwrap_or_default();
    let api = api
        .split_once('.')
        .and_then(|(major, minor)| Some((major.parse::<u64>().ok()?, minor.parse::<u64>().ok()?)));
    let schema = json.get("schema").and_then(Json::as_u64);
    api > Some(manifest::API) || schema > Some(manifest::SCHEMA)
}

/// What Hive does for `manifest`'s languages: all of them but what says which build of a server is
/// downloaded, and whose it is.
fn runs(manifest: &Manifest) -> Vec<language::Language> {
    let mut languages = manifest.languages.clone();
    for language in &mut languages {
        let server = &mut language.server;
        server.version = None;
        server.license = None;
        server.home = None;
        server.team = None;
        server.get = BTreeMap::new();
    }
    languages
}

/// The server Hive downloads for `manifest`: one at most, as the store keeps one for a plugin.
fn pin(manifest: &Manifest) -> Result<Option<Pin>, String> {
    let servers = manifest.languages.iter().map(|language| &language.server);
    let mut servers = servers.filter(|server| !server.get.is_empty());
    let Some(server) = servers.next() else {
        return Ok(None);
    };
    if servers.next().is_some() {
        return Err("it downloads more than one server".into());
    }
    let mut get = BTreeMap::new();
    for (platform, archive) in &server.get {
        let platform = match platform {
            language::Platform::DarwinArm64 => Platform::DarwinArm64,
            language::Platform::DarwinX64 => Platform::DarwinX64,
            language::Platform::LinuxArm64 => Platform::LinuxArm64,
            language::Platform::LinuxX64 => Platform::LinuxX64,
        };
        let download = Download::try_from(Get {
            url: archive.url.clone(),
            format: match archive.format {
                language::Format::Gz => Format::Gz,
                language::Format::TarGz => Format::TarGz,
                language::Format::Zip => Format::Zip,
            },
            size: archive.size,
            unpacked: archive.unpacked,
            sha256: archive.sha256.clone(),
            program: archive.program.clone(),
            team: server.team.clone().filter(|_| platform.mac()),
        });
        get.insert(platform, download.map_err(|why| format!("get: {why}"))?);
    }
    Ok(Some(Pin {
        plugin: manifest.id.clone(),
        name: server.name.clone(),
        version: server.version.clone().unwrap_or_default(),
        get,
    }))
}

/// Whether a manifest's server only reads its project.
pub fn reads(manifest: &Manifest) -> bool {
    let mut servers = manifest.languages.iter().map(|language| &language.server);
    servers.all(|server| server.access == Access::Read)
}

/// Why two of `entries` could be taken for one another: an id, or a name, that is the same or
/// looks it. One whose manifest this Hive cannot read has no name to compare, and is never
/// installed: a newer Hive reads it, and the list's repository compared all of them. Else that one
/// entry could make this Hive refuse every later list, and what they withdraw.
fn alike(entries: &[Entry]) -> Option<String> {
    let (mut ids, mut names) = (BTreeMap::new(), BTreeMap::new());
    for entry in entries {
        let name = entry.manifest.as_ref().ok().map(|manifest| &manifest.name);
        for (seen, what) in [(&mut ids, Some(&entry.id)), (&mut names, name)] {
            let Some(what) = what else { continue };
            if let Some(other) = seen.insert(looks(what), &entry.id) {
                return Some(format!("{other} and {} look the same", entry.id));
            }
        }
    }
    None
}

/// What `name` looks like at a glance: small letters, no gap or mark, and one character for those
/// that look like it.
fn looks(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars().filter(|c| c.is_alphanumeric()) {
        out.push(match c {
            '0' => 'o',
            '1' | 'i' | 'j' => 'l',
            '5' => 's',
            c => c,
        });
    }
    out.replace("rn", "m").replace("vv", "w")
}

/// The day `text` (`2026-12-30`) is, in days since 1970-01-01.
pub fn day(text: &str) -> Option<i64> {
    let digits = |part: &str, long: usize| -> Option<i64> {
        let plain = part.len() == long && part.bytes().all(|b| b.is_ascii_digit());
        plain.then(|| part.parse().ok()).flatten()
    };
    let mut parts = text.split('-');
    let year = digits(parts.next()?, 4)?;
    let month = digits(parts.next()?, 2)?;
    let day = digits(parts.next()?, 2)?;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let long = match month {
        2 => 28 + i64::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    if parts.next().is_some() || year < 1970 || !(1..=long).contains(&day) {
        return None;
    }
    // Years counted from March, so a leap day ends one.
    let (year, month) = match month > 2 {
        true => (year, month - 3),
        false => (year - 1, month + 9),
    };
    let leaps = year / 4 - year / 100 + year / 400;
    Some(year * 365 + leaps + (month * 153 + 2) / 5 + day - 719_469)
}

#[cfg(test)]
pub mod tests;

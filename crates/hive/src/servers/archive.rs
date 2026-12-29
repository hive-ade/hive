//! Checking and unpacking a server's archive (38.21a, spike §6.1). One way for every archive,
//! whoever brought it: [`unpack`] counts its bytes, takes its SHA-256 and unpacks it from the
//! same open file, so what is unpacked is what was hashed.
//!
//! Only regular files and folders come out, each under a name [`path`] accepts. A link, a
//! device, a path out of the folder, two names that are one on some disk, more than
//! [`ENTRIES`] files and folders or more bytes than the download says refuse the whole archive:
//! the caller deletes the folder. Nothing is ever written through a link: every folder and file
//! is made here, in a folder that was made here.

use std::collections::BTreeMap;
use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use hive_protocol::servers::{ServerFailure, ServerFailureKind as Kind};
use sha2::{Digest, Sha256};

use super::{Download, Format, failure};

/// The most files and folders of an archive.
pub const ENTRIES: usize = 512;
/// The most bytes of a path in it.
pub const PATH_LIMIT: usize = 255;
/// The most folders a file is deep.
pub const DEPTH_LIMIT: usize = 8;
/// What a tar may hold besides its files' bytes (headers, long names, padding): 4 MiB, past what
/// [`ENTRIES`] of them need.
const TAR_EXTRA: u64 = 4 << 20;
/// How much is copied at a time.
const CHUNK: usize = 64 << 10;

/// Checks `archive` against `download` (its size, then its SHA-256) and unpacks it into the new
/// folder `into` (0700; its files 0400, its program 0500): the bytes of its files. After an
/// error `into` may hold a part of it, which the caller deletes.
pub fn unpack(archive: &mut File, download: &Download, into: &Path) -> Result<u64, ServerFailure> {
    verify(archive, download)?;
    let mut tree = Tree::new(into, download)?;
    match download.format {
        Format::Gz => tree.file(download.program.as_bytes(), &mut GzDecoder::new(archive))?,
        Format::TarGz => {
            let most = download.unpacked + TAR_EXTRA;
            untar(Cap::new(GzDecoder::new(archive), most), &mut tree)?;
        }
        Format::Zip => unzip(archive, &mut tree)?,
    }
    if !tree.program {
        let what = format!("there is no {} in it", download.program);
        return Err(refused(&what));
    }
    Ok(download.unpacked - tree.left)
}

/// Whether `archive` is the file `download` names; it is left at its start.
fn verify(archive: &mut File, download: &Download) -> Result<(), ServerFailure> {
    let read = |e: io::Error| failure(Kind::Disk, format!("The download cannot be read: {e}"));
    let size = archive.seek(SeekFrom::End(0)).map_err(read)?;
    archive.seek(SeekFrom::Start(0)).map_err(read)?;
    if size != download.size {
        return Err(mismatch());
    }
    let mut hash = Sha256::new();
    // No more than was counted, should the file grow meanwhile.
    let mut whole = Read::take(&mut *archive, size);
    let mut chunk = vec![0; CHUNK];
    while let n @ 1.. = whole.read(&mut chunk).map_err(read)? {
        hash.update(&chunk[..n]);
    }
    archive.seek(SeekFrom::Start(0)).map_err(read)?;
    let mut hex = String::new();
    for byte in hash.finalize() {
        hex.push_str(&format!("{byte:02x}"));
    }
    match hex == download.sha256 {
        true => Ok(()),
        false => Err(mismatch()),
    }
}

/// The file is not the one Hive names (spike §10).
pub fn mismatch() -> ServerFailure {
    let message = "The download is not the file Hive's list names. It was deleted.";
    failure(Kind::Mismatch, message)
}

/// The archive breaks the rule `why`.
fn refused(why: &str) -> ServerFailure {
    let message = format!("The download was refused and deleted: {why}.");
    failure(Kind::Archive, message)
}

fn damaged(why: &dyn std::fmt::Display) -> ServerFailure {
    refused(&format!("its archive is damaged ({why})"))
}

/// The path `name` of an archive's file as a safe relative path, or why it is refused: printable
/// ASCII without `\` or `:`, each part a real name (never empty, `.` or `..`), at most
/// [`PATH_LIMIT`] bytes and [`DEPTH_LIMIT`] folders. ASCII only, so no two accepted names can be
/// the same once a disk normalises Unicode (APFS does), nor differ in a letter's case in a way
/// `to_ascii_lowercase` does not see.
pub fn path(name: &[u8]) -> Result<&str, String> {
    let shown = || crate::plugins::clip(&String::from_utf8_lossy(name));
    let plain = |b: &u8| (b' '..=b'~').contains(b) && !matches!(b, b'\\' | b':');
    let text = std::str::from_utf8(name).unwrap_or_default();
    if name.len() > PATH_LIMIT {
        return Err(format!("{} is longer than {PATH_LIMIT} bytes", shown()));
    }
    if !name.iter().all(plain) {
        return Err(format!("{} is not a plain name", shown()));
    }
    let parts = text.split('/');
    if parts.clone().any(|part| matches!(part, "" | "." | "..")) {
        return Err(format!("{:?} is not a path inside its folder", shown()));
    }
    if parts.count() > DEPTH_LIMIT + 1 {
        return Err(format!(
            "{} is more than {DEPTH_LIMIT} folders deep",
            shown()
        ));
    }
    Ok(text)
}

/// One name of an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Node {
    /// As the archive writes it.
    exact: String,
    folder: bool,
    /// Whether the archive lists it, not only a file inside it.
    listed: bool,
}

/// The names an archive used so far, by their lower-case form.
#[derive(Debug, Default)]
struct Names(BTreeMap<String, Node>);

impl Names {
    /// Takes the file or folder `name`: its path, or why the archive is refused (a name
    /// [`path`] refuses, one listed twice, one that differs from another only in case, a file
    /// where a folder is, too many).
    fn add<'a>(&mut self, name: &'a [u8], folder: bool) -> Result<&'a str, String> {
        // A folder's name ends with `/` in a zip and in most tars.
        let bare = match folder {
            true => name.strip_suffix(b"/").unwrap_or(name),
            false => name,
        };
        let path = path(bare)?;
        for (at, _) in path.match_indices('/') {
            self.take(&path[..at], true, false)?;
        }
        self.take(path, folder, true)?;
        Ok(path)
    }

    fn take(&mut self, path: &str, folder: bool, listed: bool) -> Result<(), String> {
        let key = path.to_ascii_lowercase();
        let Some(there) = self.0.get_mut(&key) else {
            if self.0.len() == ENTRIES {
                return Err(format!("it has more than {ENTRIES} files and folders"));
            }
            let exact = path.to_owned();
            self.0.insert(
                key,
                Node {
                    exact,
                    folder,
                    listed,
                },
            );
            return Ok(());
        };
        if there.exact != path {
            return Err(format!("{} and {path} differ only in case", there.exact));
        }
        if !(there.folder && folder) || (there.listed && listed) {
            return Err(format!("{path} is there twice"));
        }
        there.listed |= listed;
        Ok(())
    }
}

/// The folder an archive is unpacked into.
struct Tree<'a> {
    into: &'a Path,
    download: &'a Download,
    names: Names,
    /// The bytes its files may still have.
    left: u64,
    /// Whether the program is there.
    program: bool,
}

impl<'a> Tree<'a> {
    /// The new folder `into`; one already there is an error.
    fn new(into: &'a Path, download: &'a Download) -> Result<Self, ServerFailure> {
        let tree = Self {
            into,
            download,
            names: Names::default(),
            left: download.unpacked,
            program: false,
        };
        let made = crate::mode::folder(&mut DirBuilder::new(), 0o700).create(into);
        made.map_err(|e| tree.unwritten(&e))?;
        Ok(tree)
    }

    fn folder(&mut self, name: &[u8]) -> Result<(), ServerFailure> {
        let path = self.names.add(name, true).map_err(|why| refused(&why))?;
        self.make(path)
    }

    /// Writes the file `name` from `from`, stopping at the bytes the download may have.
    fn file(&mut self, name: &[u8], from: &mut dyn Read) -> Result<(), ServerFailure> {
        let path = self.names.add(name, false).map_err(|why| refused(&why))?;
        let program = path == self.download.program;
        let target: PathBuf = self.into.join(path);
        self.make(path.rsplit_once('/').map_or("", |(folder, _)| folder))?;
        let mode = if program { 0o500 } else { 0o400 };
        let mut options = OpenOptions::new();
        let options = crate::mode::create(options.write(true).create_new(true), mode);
        let download = self.download;
        let failed = |e: io::Error| unwritten(download, &e);
        let mut out = options.open(&target).map_err(failed)?;
        let mut chunk = vec![0; CHUNK];
        // One byte more than it may have is enough to refuse it.
        let mut from = from.take(self.left + 1);
        while let n @ 1.. = from.read(&mut chunk).map_err(|e| damaged(&e))? {
            self.left = (self.left.checked_sub(n as u64))
                .ok_or_else(|| refused("it unpacks to more bytes than Hive's list says"))?;
            out.write_all(&chunk[..n]).map_err(failed)?;
        }
        if program {
            // On the disk before it has a server's name: a power cut leaves no empty one.
            out.sync_all().map_err(failed)?;
        }
        self.program |= program;
        Ok(())
    }

    /// Makes the folder `folder` of the archive with those above it, never `into` or one above:
    /// once `into` is deleted (by the start of a service after the one that ran this was killed)
    /// nothing can be written any more.
    fn make(&self, folder: &str) -> Result<(), ServerFailure> {
        let mut at = self.into.to_owned();
        for part in folder.split_terminator('/') {
            at.push(part);
            if !at.exists() {
                let made = crate::mode::folder(&mut DirBuilder::new(), 0o700).create(&at);
                made.map_err(|e| self.unwritten(&e))?;
            }
        }
        Ok(())
    }

    fn unwritten(&self, why: &io::Error) -> ServerFailure {
        unwritten(self.download, why)
    }
}

/// It could not be written: the system's words, and the space an install needs.
pub fn unwritten(download: &Download, why: &io::Error) -> ServerFailure {
    let bytes = download.size + download.unpacked;
    let message = format!(
        "It could not be written: {why}. It needs {} MB of free space.",
        bytes.div_ceil(1_000_000)
    );
    failure(Kind::Disk, message)
}

/// Unpacks the tar `from` into `tree`. Anything but a file or a folder refuses it: a hard link,
/// a symbolic one, a device, a pipe, a sparse file, a global header.
fn untar(from: impl Read, tree: &mut Tree) -> Result<(), ServerFailure> {
    let mut archive = tar::Archive::new(from);
    let failed = |e: io::Error| damaged(&e);
    for entry in archive.entries().map_err(failed)? {
        let mut entry = entry.map_err(failed)?;
        let name = entry.path_bytes().into_owned();
        let kind = entry.header().entry_type();
        if kind.is_file() {
            tree.file(&name, &mut entry)?;
        } else if kind.is_dir() {
            tree.folder(&name)?;
        } else {
            return Err(special(&name));
        }
    }
    Ok(())
}

/// Unpacks the zip `from` into `tree`.
fn unzip(from: &mut File, tree: &mut Tree) -> Result<(), ServerFailure> {
    /// The bits of a Unix mode that say what a file is, and the two kinds taken.
    const KIND: u32 = 0o170_000;
    const FILE: u32 = 0o100_000;
    const FOLDER: u32 = 0o040_000;
    let mut archive = zip::ZipArchive::new(from).map_err(|e| damaged(&e))?;
    // The reader keeps one of two entries with the same name.
    if archive.has_duplicate_names() {
        return Err(refused("a name is there twice"));
    }
    for at in 0..archive.len() {
        let mut entry = archive.by_index(at).map_err(|e| damaged(&e))?;
        let name = entry.name_raw().to_vec();
        let folder = name.ends_with(b"/");
        match (entry.unix_mode().unwrap_or_default() & KIND, folder) {
            (0 | FILE, false) => tree.file(&name, &mut entry)?,
            (0 | FOLDER, true) => tree.folder(&name)?,
            _ => return Err(special(&name)),
        }
    }
    Ok(())
}

fn special(name: &[u8]) -> ServerFailure {
    let shown = crate::plugins::clip(&String::from_utf8_lossy(name));
    refused(&format!("{shown} is a link or a device, not a file"))
}

/// A reader that fails past `left` bytes: a small archive that unpacks to endless headers ends.
struct Cap<R> {
    from: R,
    left: u64,
}

impl<R> Cap<R> {
    fn new(from: R, left: u64) -> Self {
        Self { from, left }
    }
}

impl<R: Read> Read for Cap<R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let n = self.from.read(into)?;
        self.left = (self.left.checked_sub(n as u64))
            .ok_or_else(|| io::Error::other("larger than it may be"))?;
        Ok(n)
    }
}

#[cfg(test)]
mod tests;

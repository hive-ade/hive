//! One JSON file of the service's own in Hive's folder (22.1): read within a size cap, written
//! atomically with mode `0600`, never past that cap (what is written is always read back). Used
//! by the worktree stores ([`crate::worktree_store`]), the port blocks, the offered pull
//! requests and the review links.
//!
//! A file Hive cannot use is never written over: the data of every other worktree, port or link
//! stays on disk. One that does not parse or is over its cap (a newer Hive's, after a downgrade;
//! a cut write) is moved aside to `<name>.corrupt`, replacing an older one, and reads as missing;
//! one that cannot be read at all (its permissions, a folder in its place), or not moved aside,
//! stays where it is and every save is refused until it can be read. Each is said once in the
//! log, without any of its content.

use std::io::{self, BufWriter, Read, Write};
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::error::Category;

use crate::wrapper::write_atomic_with;

/// A JSON file holding a `T`, of at most `limit` bytes.
pub struct JsonStore<T> {
    file: PathBuf,
    limit: u64,
    pretty: bool,
    /// Why the file in place cannot be used, while it cannot: saves are refused.
    blocked: Mutex<Option<String>>,
    data: PhantomData<fn() -> T>,
}

/// What [`JsonStore::peek`] found in the file.
enum Found<T> {
    Missing,
    Valid(T),
    /// It does not parse or is over the cap: why, never its content.
    Corrupt(String),
    /// It cannot be read.
    Unreadable(io::Error),
}

impl<T: Serialize + DeserializeOwned> JsonStore<T> {
    /// The file `file`, written compact.
    pub fn new(file: PathBuf, limit: u64) -> Self {
        Self {
            file,
            limit,
            pretty: false,
            blocked: Mutex::new(None),
            data: PhantomData,
        }
    }

    /// The same, written indented.
    pub fn pretty(self) -> Self {
        Self {
            pretty: true,
            ..self
        }
    }

    /// The file's `T`; none when it is missing. A file that cannot be used reads as none: moved
    /// aside when it is corrupt, kept (and every save refused) when it cannot be read or moved.
    pub fn read(&self) -> Option<T> {
        let blocked = match self.found() {
            Found::Valid(value) => return Some(value),
            Found::Missing => return None,
            Found::Corrupt(why) => match self.set_aside() {
                Ok(aside) => {
                    *self.blocked() = None;
                    warn(&format!(
                        "{} is ignored ({why}), moved to {}",
                        self.file.display(),
                        aside.display()
                    ));
                    return None;
                }
                Err(err) => format!("is not valid ({why}) and cannot be moved aside ({err})"),
            },
            Found::Unreadable(err) => format!("cannot be read ({err})"),
        };
        let mut kept = self.blocked();
        if kept.as_deref() != Some(blocked.as_str()) {
            warn(&format!(
                "{} {blocked}: nothing is saved over it",
                self.file.display()
            ));
            *kept = Some(blocked);
        }
        None
    }

    /// The file's `T`, when it holds a valid one; nothing is moved aside or said.
    pub fn peek(&self) -> Option<T> {
        match self.found() {
            Found::Valid(value) => Some(value),
            _ => None,
        }
    }

    /// The file's `T`, or the default when there is no file; `None` when the one there cannot be
    /// used. As [`JsonStore::peek`], nothing is moved aside or said.
    pub fn told(&self) -> Option<T>
    where
        T: Default,
    {
        match self.found() {
            Found::Valid(value) => Some(value),
            Found::Missing => Some(T::default()),
            _ => None,
        }
    }

    /// Saves `value`. Refused, with the reason, when it would be over the cap or the file in
    /// place could not be used when last read (it is never written over); the folder is made
    /// when missing. Written as it is made, never whole in memory: the buffers a large file
    /// (37.10's) would take at every save stay with macOS' allocator.
    pub fn write(&self, value: &T) -> io::Result<()> {
        if let Some(blocked) = self.blocked().as_deref() {
            return Err(io::Error::other(format!(
                "{} {blocked}, so it is not written over",
                self.name()
            )));
        }
        self.file.parent().map_or(Ok(()), std::fs::create_dir_all)?;
        write_atomic_with(&self.file, 0o600, |file| {
            let mut to = BufWriter::new(Capped {
                to: file,
                left: self.limit,
                over: format!("{} would be over {} bytes", self.name(), self.limit),
            });
            if self.pretty {
                serde_json::to_writer_pretty(&mut to, value)?;
            } else {
                serde_json::to_writer(&mut to, value)?;
            }
            to.flush()
        })
    }

    /// What the file holds; a file found usable (or missing) lifts an earlier block.
    fn found(&self) -> Found<T> {
        let found = found(&self.file, self.limit);
        if matches!(found, Found::Valid(_) | Found::Missing) {
            *self.blocked() = None;
        }
        found
    }

    /// Moves the file to `<name>.corrupt` (a link as itself, never followed).
    fn set_aside(&self) -> io::Result<PathBuf> {
        let mut aside = self.file.clone().into_os_string();
        aside.push(".corrupt");
        let aside = PathBuf::from(aside);
        std::fs::rename(&self.file, &aside)?;
        Ok(aside)
    }

    fn name(&self) -> String {
        let name = self.file.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    }

    fn blocked(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.blocked.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The `T` in `file`, of at most `limit` bytes, for a file the service writes over whatever it
/// held (its content is not worth keeping): none when it is missing, and none, said in the log,
/// when it cannot be used. Nothing is moved aside.
pub fn read_in_place<T: DeserializeOwned>(file: &Path, limit: u64) -> Option<T> {
    let said = match found(file, limit) {
        Found::Valid(value) => return Some(value),
        Found::Missing => return None,
        Found::Corrupt(why) => format!("is ignored ({why})"),
        Found::Unreadable(err) => format!("cannot be read ({err})"),
    };
    warn(&format!("{} {said}", file.display()));
    None
}

fn found<T: DeserializeOwned>(file: &Path, limit: u64) -> Found<T> {
    let file = match std::fs::File::open(file) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Found::Missing,
        Err(err) => return Found::Unreadable(err),
    };
    let mut bytes = Vec::new();
    // Not a byte past the cap is read, however large the file.
    if let Err(err) = file.take(limit + 1).read_to_end(&mut bytes) {
        return Found::Unreadable(err);
    }
    if bytes.len() as u64 > limit {
        return Found::Corrupt(format!("over {limit} bytes"));
    }
    match serde_json::from_slice(&bytes) {
        Ok(value) => Found::Valid(value),
        Err(err) => Found::Corrupt(invalid(&err)),
    }
}

/// Why a file does not parse, with where but never what it holds (serde's own message may quote
/// a value from it).
fn invalid(err: &serde_json::Error) -> String {
    let what = match err.classify() {
        Category::Eof => "cut short",
        Category::Data => "not in the shape this Hive writes",
        Category::Syntax | Category::Io => "not JSON",
    };
    format!("{what} at line {} column {}", err.line(), err.column())
}

/// Writes at most `left` bytes to `to`; one more is refused, saying `over`.
struct Capped<W> {
    to: W,
    left: u64,
    over: String,
}

impl<W: Write> Write for Capped<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() as u64 > self.left {
            return Err(io::Error::other(self.over.clone()));
        }
        let written = self.to.write(bytes)?;
        self.left -= written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.to.flush()
    }
}

/// Logs a warning about a store's file (stderr, the service's log). Tests read back what their
/// own thread logged with [`warnings`].
pub fn warn(line: &str) {
    eprintln!("hive: warning: {line}");
    #[cfg(test)]
    WARNINGS.with(|lines| lines.borrow_mut().push(line.to_owned()));
}

#[cfg(test)]
thread_local! {
    static WARNINGS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The warnings this thread logged since the last call.
#[cfg(test)]
pub fn warnings() -> Vec<String> {
    WARNINGS.with(|lines| std::mem::take(&mut *lines.borrow_mut()))
}

#[cfg(test)]
mod tests;

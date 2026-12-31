//! What the app is told of the servers' store (38.21a, `docs/spike/plugins-languages.md` §6):
//! each language server Hive can download, what is installed of it, a download on its way and
//! why the last one failed. The service works it all out; the app shows it.

use serde::{Deserialize, Serialize};

/// The server of one plugin, as the store has it now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredServer {
    /// The plugin's id (`rust`), as `install_server` names it.
    pub plugin: String,
    /// The server's name, for people (`rust-analyzer`).
    pub name: String,
    /// The version Hive names for this computer and its download's size; `None` when there is
    /// no build for it (then nothing can be installed).
    pub offered: Option<ServerVersion>,
    /// The version installed and its size on disk.
    pub installed: Option<ServerVersion>,
    /// Whether installing now would replace what is installed with another build.
    pub update: bool,
    /// The download on its way. An update's leaves `installed` as it is until it is done.
    pub download: Option<ServerDownload>,
    /// Why the last install failed; `None` once another starts.
    pub failed: Option<ServerFailure>,
    /// The bytes a removal could not delete: tried again when the service starts.
    pub left: u64,
    /// Why the version installed was withdrawn from Hive's list (39.12f): it never starts again,
    /// and can only be removed, or updated.
    #[serde(default)]
    pub withdrawn: Option<String>,
}

/// A version of a server and its bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerVersion {
    pub version: String,
    pub bytes: u64,
}

/// How far a download is: `received` of `size` bytes, 0 while it waits for its turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerDownload {
    pub received: u64,
    pub size: u64,
}

/// Why an install failed: what kind of failure (which actions the app offers) and what to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerFailure {
    pub kind: ServerFailureKind,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerFailureKind {
    /// No connection, an HTTP error, a download that stalled or took too long, a redirect to a
    /// host Hive does not download from.
    Network,
    /// Not the file Hive names: another size or SHA-256.
    Mismatch,
    /// The archive breaks a rule (a link, a path outside it, too many files, a damaged one).
    Archive,
    /// Its program is not signed by its publisher.
    Publisher,
    /// It could not be written (a full disk, a folder that is not writable).
    Disk,
    /// Anything else: `hive-plugins` missing, or ended before it was done.
    Other,
}

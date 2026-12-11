//! What Hive does for a plugin (31.2g, spike §6, the WIT's `host`): every effect a plugin has
//! goes through here, judged by what the user granted it. A call the plugin was not granted, or
//! one past the grant (a path out of the worktree, a host or a program not granted), answers
//! [`Error::Denied`]; one Hive cannot make here [`Error::Unsupported`] (`files` and `process` in
//! a remote space, a secret where there is no Keychain); one past its time [`Error::Timeout`]
//! (no call outlasts the plugin's own call); any other failure [`Error::Failed`] with why.
//!
//! In a WebAssembly build each goes to Hive. Natively they go to the thread's
//! [`crate::testing::FakeHost`], or answer [`Error::Unsupported`] when there is none (a `log`
//! does nothing).

pub use crate::__private::bindings::hive::plugin::host::{
    DirEntry, Level, Output, Request, Response, Setting,
};
use crate::{Agent, Error};

#[cfg(target_family = "wasm")]
use crate::__private::bindings::hive::plugin::host as imp;
#[cfg(not(target_family = "wasm"))]
use crate::testing::fake as imp;

/// A line of the plugin's log, the one Settings → Plugins shows; never in Hive's own log. A
/// WASI program's printed output goes there too.
pub fn log(level: Level, message: &str) {
    imp::log(level, message);
}

/// `files: "read"`: the entries of the folder `path` (relative, `""` for its root) of the
/// worktree `worktree` (its path, one Hive follows), sorted by name, at most 4,096; never a
/// `.git`, a link never a folder.
pub fn list_dir(worktree: &str, path: &str) -> Result<Vec<DirEntry>, Error> {
    imp::list_dir(worktree, path)
}

/// `files: "read"`: the text of the file `path` (relative) of the worktree `worktree`: UTF-8,
/// at most 1 MiB, never inside a `.git`, never through a link that leads out of it.
pub fn read_file(worktree: &str, path: &str) -> Result<String, Error> {
    imp::read_file(worktree, path)
}

/// `network`: `request` to a host the grant names, over `https` only, never to a private
/// address: `GET`, `HEAD`, `POST`, `PUT`, `PATCH`, `DELETE` or `OPTIONS`, at most 64 headers
/// and a body of 1 MiB; the answer at most 8 MiB, within 30 s, 10 requests a second; a redirect
/// is the answer, never followed.
pub fn https_request(request: &Request) -> Result<Response, Error> {
    imp::https_request(request)
}

/// `process`: the granted program `program`, by name (found on the login `PATH`, never a
/// path, never through a shell), with `args` (at most 256), in the worktree `cwd`; no input, at
/// most 4 MiB of output and 60 s.
pub fn run(program: &str, args: &[&str], cwd: &str) -> Result<Output, Error> {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    imp::run(program, &args, cwd)
}

/// `agents: "read"`: every live agent, its state, title and activity only.
pub fn list_agents() -> Result<Vec<Agent>, Error> {
    imp::list_agents()
}

/// `notify`: a notification, `title` at most 256 characters and `body` 1,024, at most 3 a
/// minute.
pub fn notify(title: &str, body: &str) -> Result<(), Error> {
    imp::notify(title, body)
}

/// The setting `key` of the manifest's `settings`: the user's value, else its default; a
/// `secret` from the Keychain, `None` until the user gives one.
pub fn get_setting(key: &str) -> Result<Option<Setting>, Error> {
    imp::get_setting(key)
}

/// The value kept under `key` in the plugin's own store, if any.
pub fn storage_get(key: &str) -> Result<Option<String>, Error> {
    imp::storage_get(key)
}

/// Keeps `value` under `key` (1–256 bytes) in the plugin's own store (at most 1,024 keys and
/// 1 MiB in all); `None` removes it.
pub fn storage_set(key: &str, value: Option<&str>) -> Result<(), Error> {
    imp::storage_set(key, value)
}

/// Asks Hive to render the view or status item `id` of the manifest again, wherever it is
/// shown: after a change the plugin saw (an event, a timer). At most 10 renders of a view a
/// second; asks made meanwhile make one more.
pub fn refresh_view(id: &str) -> Result<(), Error> {
    imp::refresh_view(id)
}

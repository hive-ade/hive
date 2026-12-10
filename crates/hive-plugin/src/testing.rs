//! A fake host (spike §8), so a plugin's own `cargo test` runs natively, without Hive: it
//! records every host call the plugin makes and answers it from fixtures the test gave. Only on
//! targets other than WebAssembly, so it is never in a plugin's component.
//!
//! [`FakeHost::install`] makes one the host of the test's thread (each Rust test runs on its own
//! thread) until it is dropped. A call it has no fixture for fails with
//! [`Error::Failed`] naming the call; a call of a permission the test took away with
//! [`FakeHost::deny`] answers [`Error::Denied`], as Hive does for one the user did not grant.
//! `notify`, `log` and `refresh-view` always succeed; the store (`storage-get`, `storage-set`)
//! works, in memory. Hive's limits (sizes, rates, deadlines) are not checked here.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::host::{DirEntry, Level, Output, Request, Response, Setting};
use crate::{Agent, Error};

/// A host call as the plugin made it.
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    Log {
        level: Level,
        message: String,
    },
    ListDir {
        worktree: String,
        path: String,
    },
    ReadFile {
        worktree: String,
        path: String,
    },
    HttpsRequest(Request),
    Run {
        program: String,
        args: Vec<String>,
        cwd: String,
    },
    ListAgents,
    Notify {
        title: String,
        body: String,
    },
    GetSetting {
        key: String,
    },
    StorageGet {
        key: String,
    },
    StorageSet {
        key: String,
        value: Option<String>,
    },
    RefreshView {
        id: String,
    },
}

impl Call {
    /// The manifest's permission the call needs, if any.
    pub fn permission(&self) -> Option<Permission> {
        match self {
            Call::ListDir { .. } | Call::ReadFile { .. } => Some(Permission::Files),
            Call::HttpsRequest(_) => Some(Permission::Network),
            Call::Run { .. } => Some(Permission::Process),
            Call::ListAgents => Some(Permission::Agents),
            Call::Notify { .. } => Some(Permission::Notify),
            Call::Log { .. }
            | Call::GetSetting { .. }
            | Call::StorageGet { .. }
            | Call::StorageSet { .. }
            | Call::RefreshView { .. } => None,
        }
    }
}

/// A permission of the manifest's `permissions`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Files,
    Network,
    Process,
    Agents,
    Notify,
}

type Answers<K, T> = BTreeMap<K, Result<T, Error>>;

/// What a fake host was told and asked.
#[derive(Default)]
struct State {
    calls: Vec<Call>,
    denied: Vec<Permission>,
    dirs: Answers<(String, String), Vec<DirEntry>>,
    files: Answers<(String, String), String>,
    responses: Answers<(String, String), Response>,
    programs: Answers<(String, Vec<String>), Output>,
    agents: Option<Result<Vec<Agent>, Error>>,
    settings: BTreeMap<String, Option<Setting>>,
    storage: BTreeMap<String, String>,
}

thread_local! {
    /// The thread's fake host, if a test installed one.
    static CURRENT: RefCell<Option<Rc<RefCell<State>>>> = const { RefCell::new(None) };
}

/// The host of the test's thread while it lives: see the module's documentation.
pub struct FakeHost {
    state: Rc<RefCell<State>>,
}

impl FakeHost {
    /// A fake host with no fixtures, from now on the host of this thread (in place of any
    /// other).
    pub fn install() -> FakeHost {
        let state = Rc::new(RefCell::new(State::default()));
        CURRENT.set(Some(state.clone()));
        FakeHost { state }
    }

    /// Every call of `permission` from now on answers [`Error::Denied`].
    pub fn deny(&self, permission: Permission) -> &Self {
        self.state.borrow_mut().denied.push(permission);
        self
    }

    /// What `list-dir` answers for the folder `path` of `worktree`.
    pub fn dir(&self, worktree: &str, path: &str, answer: Result<Vec<DirEntry>, Error>) -> &Self {
        let key = (worktree.to_owned(), path.to_owned());
        self.state.borrow_mut().dirs.insert(key, answer);
        self
    }

    /// What `read-file` answers for the file `path` of `worktree`.
    pub fn file(&self, worktree: &str, path: &str, answer: Result<String, Error>) -> &Self {
        let key = (worktree.to_owned(), path.to_owned());
        self.state.borrow_mut().files.insert(key, answer);
        self
    }

    /// What `https-request` answers for a `method` request to `url`.
    pub fn response(&self, method: &str, url: &str, answer: Result<Response, Error>) -> &Self {
        let key = (method.to_owned(), url.to_owned());
        self.state.borrow_mut().responses.insert(key, answer);
        self
    }

    /// What `run` answers for `program` with `args`, in any worktree.
    pub fn program(&self, program: &str, args: &[&str], answer: Result<Output, Error>) -> &Self {
        let args = args.iter().map(|arg| (*arg).to_owned()).collect();
        let key = (program.to_owned(), args);
        self.state.borrow_mut().programs.insert(key, answer);
        self
    }

    /// What `list-agents` answers.
    pub fn agents(&self, answer: Result<Vec<Agent>, Error>) -> &Self {
        self.state.borrow_mut().agents = Some(answer);
        self
    }

    /// What `get-setting` answers for `key`.
    pub fn setting(&self, key: &str, value: Option<Setting>) -> &Self {
        self.state
            .borrow_mut()
            .settings
            .insert(key.to_owned(), value);
        self
    }

    /// `value` kept under `key` in the plugin's store.
    pub fn stored(&self, key: &str, value: &str) -> &Self {
        let (key, value) = (key.to_owned(), value.to_owned());
        self.state.borrow_mut().storage.insert(key, value);
        self
    }

    /// Every host call made so far, in order (denied ones too).
    pub fn calls(&self) -> Vec<Call> {
        self.state.borrow().calls.clone()
    }

    /// What the plugin's store holds now.
    pub fn storage(&self) -> BTreeMap<String, String> {
        self.state.borrow().storage.clone()
    }
}

impl Drop for FakeHost {
    /// The thread has no host any more, unless another fake took this one's place.
    fn drop(&mut self) {
        CURRENT.with_borrow_mut(|current| {
            if current
                .as_ref()
                .is_some_and(|it| Rc::ptr_eq(it, &self.state))
            {
                *current = None;
            }
        });
    }
}

/// The host calls of [`crate::host`] on a native target: to the thread's fake host.
pub(crate) mod fake {
    use super::*;

    /// `call` recorded by the thread's fake host and answered by `answer`, or refused when
    /// its permission is denied; [`Error::Unsupported`] without a fake host.
    fn ask<T>(
        call: Call,
        answer: impl FnOnce(&mut State) -> Option<Result<T, Error>>,
    ) -> Result<T, Error> {
        let Some(state) = CURRENT.with_borrow(Clone::clone) else {
            return Err(Error::Unsupported);
        };
        let mut state = state.borrow_mut();
        let denied = call
            .permission()
            .is_some_and(|it| state.denied.contains(&it));
        state.calls.push(call.clone());
        if denied {
            return Err(Error::Denied);
        }
        answer(&mut state).unwrap_or_else(|| {
            Err(Error::Failed(format!(
                "the fake host has no answer for {call:?}"
            )))
        })
    }

    pub fn log(level: Level, message: &str) {
        let message = message.to_owned();
        // Nothing to say without a fake host.
        let _ = ask(Call::Log { level, message }, |_| Some(Ok(())));
    }

    pub fn list_dir(worktree: &str, path: &str) -> Result<Vec<DirEntry>, Error> {
        let key = (worktree.to_owned(), path.to_owned());
        let call = Call::ListDir {
            worktree: key.0.clone(),
            path: key.1.clone(),
        };
        ask(call, |state| state.dirs.get(&key).cloned())
    }

    pub fn read_file(worktree: &str, path: &str) -> Result<String, Error> {
        let key = (worktree.to_owned(), path.to_owned());
        let call = Call::ReadFile {
            worktree: key.0.clone(),
            path: key.1.clone(),
        };
        ask(call, |state| state.files.get(&key).cloned())
    }

    pub fn https_request(request: &Request) -> Result<Response, Error> {
        let key = (request.method.clone(), request.url.clone());
        let call = Call::HttpsRequest(request.clone());
        ask(call, |state| state.responses.get(&key).cloned())
    }

    pub fn run(program: &str, args: &[String], cwd: &str) -> Result<Output, Error> {
        let key = (program.to_owned(), args.to_vec());
        let call = Call::Run {
            program: key.0.clone(),
            args: key.1.clone(),
            cwd: cwd.to_owned(),
        };
        ask(call, |state| state.programs.get(&key).cloned())
    }

    pub fn list_agents() -> Result<Vec<Agent>, Error> {
        ask(Call::ListAgents, |state| state.agents.clone())
    }

    pub fn notify(title: &str, body: &str) -> Result<(), Error> {
        let (title, body) = (title.to_owned(), body.to_owned());
        ask(Call::Notify { title, body }, |_| Some(Ok(())))
    }

    pub fn get_setting(key: &str) -> Result<Option<Setting>, Error> {
        let key = key.to_owned();
        let found = |state: &mut State| state.settings.get(&key).cloned().map(Ok);
        ask(Call::GetSetting { key: key.clone() }, found)
    }

    pub fn storage_get(key: &str) -> Result<Option<String>, Error> {
        let key = key.to_owned();
        let found = |state: &mut State| Some(Ok(state.storage.get(&key).cloned()));
        ask(Call::StorageGet { key: key.clone() }, found)
    }

    pub fn storage_set(key: &str, value: Option<&str>) -> Result<(), Error> {
        let (key, value) = (key.to_owned(), value.map(str::to_owned));
        let call = Call::StorageSet {
            key: key.clone(),
            value: value.clone(),
        };
        ask(call, |state| {
            match value {
                Some(value) => state.storage.insert(key, value),
                None => state.storage.remove(&key),
            };
            Some(Ok(()))
        })
    }

    pub fn refresh_view(id: &str) -> Result<(), Error> {
        let id = id.to_owned();
        ask(Call::RefreshView { id }, |_| Some(Ok(())))
    }
}

#[cfg(test)]
mod tests;

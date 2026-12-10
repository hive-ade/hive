//! The plugin's host calls (31.2g, `docs/spike/plugins.md` §6, the WIT's `host`): each but
//! `https-request` is asked of the service over the frames ([`crate::runtime::Host`]), which
//! checks it against what the user granted and answers; `https-request` is made here
//! ([`crate::net`]), within the `network` the service granted the running call. Nothing the
//! guest says about itself is taken as a grant.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use hive_protocol::plugin::host::{Answer, DENIED, TIMEOUT, UNSUPPORTED};
use serde_json::{Value as Json, json};

use crate::bindings::hive::plugin::host::{
    DirEntry, Host, Level, Output, Request, Response, Setting,
};
use crate::bindings::hive::plugin::types::{Agent, Error};
use crate::net::{self, Refusal};
use crate::runtime::{Guest, one_line};

/// The most bytes of a host call's arguments: past them it is refused here, never sent (a frame
/// holds at most 4 MiB, and nothing a host call takes is that large).
pub const ARGS_LIMIT: usize = 2 << 20;

fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The refusal the service's `why` names, or why it failed.
fn refusal(why: &str) -> Error {
    match why {
        DENIED => Error::Denied,
        UNSUPPORTED => Error::Unsupported,
        TIMEOUT => Error::Timeout,
        _ => Error::Failed(one_line(why)),
    }
}

/// A writer that only counts, and fails past [`ARGS_LIMIT`] bytes.
struct Counted(usize);

impl std::io::Write for Counted {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 += buf.len();
        match self.0 > ARGS_LIMIT {
            true => Err(std::io::ErrorKind::FileTooLarge.into()),
            false => Ok(buf.len()),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// An answer the call does not read.
fn strange(value: &Json) -> Error {
    Error::Failed(format!("the service answered {value}"))
}

/// The text of `value`.
fn text(value: &Json) -> Option<String> {
    value.as_str().map(str::to_owned)
}

/// Nothing, or the text of `value`.
fn maybe_text(value: &Json) -> Option<Option<String>> {
    match value {
        Json::Null => Some(None),
        value => text(value).map(Some),
    }
}

/// `null`.
fn nothing(value: &Json) -> Option<()> {
    value.is_null().then_some(())
}

/// The entries of a folder.
fn entries(value: &Json) -> Option<Vec<DirEntry>> {
    let entry = |entry: &Json| {
        Some(DirEntry {
            name: text(&entry["name"])?,
            folder: entry["folder"].as_bool()?,
        })
    };
    value.as_array()?.iter().map(entry).collect()
}

/// How a program ended.
fn output(value: &Json) -> Option<Output> {
    let status = match &value["status"] {
        Json::Null => None,
        status => Some(i32::try_from(status.as_i64()?).ok()?),
    };
    Some(Output {
        status,
        stdout: text(&value["stdout"])?,
        stderr: text(&value["stderr"])?,
    })
}

/// The agents.
fn agents(value: &Json) -> Option<Vec<Agent>> {
    let agent = |agent: &Json| {
        Some(Agent {
            id: text(&agent["id"])?,
            state: text(&agent["state"])?,
            title: text(&agent["title"])?,
            activity: text(&agent["activity"])?,
        })
    };
    value.as_array()?.iter().map(agent).collect()
}

/// A setting's value, or none.
fn setting(value: &Json) -> Option<Option<Setting>> {
    match value {
        Json::Null => Some(None),
        Json::Bool(on) => Some(Some(Setting::Boolean(*on))),
        Json::String(text) => Some(Some(Setting::Text(text.clone()))),
        Json::Number(n) => Some(Some(Setting::Number(n.as_f64()?))),
        _ => None,
    }
}

impl Guest {
    /// The host call `call` with `args`, asked of the service, its value read by `read`. `Err`
    /// (a trap) only when the service could not be asked.
    fn ask<T>(
        &mut self,
        call: &str,
        args: Json,
        read: fn(&Json) -> Option<T>,
    ) -> wasmtime::Result<Result<T, Error>> {
        Ok(self
            .answer(call, args)?
            .and_then(|value| read(&value).ok_or(strange(&value))))
    }

    /// [`Guest::ask`]'s answer, its value as the service gave it.
    fn answer(&mut self, call: &str, args: Json) -> wasmtime::Result<Result<Json, Error>> {
        // Measured as it is written, given up past the limit: never the whole of a guest's
        // 100 MiB text, escaped.
        let mut counted = Counted(0);
        let written = serde_json::to_writer(&mut counted, &args).is_ok();
        if !(written && std::io::Write::flush(&mut counted).is_ok()) {
            let why = format!("its arguments are larger than {ARGS_LIMIT} bytes");
            return Ok(Err(Error::Failed(why)));
        }
        let answer = lock(&self.host)
            .call(call, args)
            .map_err(wasmtime::Error::msg)?;
        Ok(match answer {
            Answer::Value(value) => Ok(value),
            Answer::Error(why) => Err(refusal(&why)),
            Answer::Trap(why) | Answer::Timeout(why) => Err(Error::Failed(one_line(&why))),
        })
    }
}

impl Host for Guest {
    fn log(&mut self, level: Level, message: String) -> wasmtime::Result<()> {
        let level = match level {
            Level::Debug => "debug",
            Level::Info => "info",
            Level::Warn => "warn",
            Level::Error => "error",
        };
        let args = json!({"level": level, "message": message});
        // What the service answered a log does not matter to the plugin.
        self.ask("log", args, |_| Some(())).map(drop)
    }

    fn list_dir(
        &mut self,
        worktree: String,
        path: String,
    ) -> wasmtime::Result<Result<Vec<DirEntry>, Error>> {
        self.ask(
            "list-dir",
            json!({"worktree": worktree, "path": path}),
            entries,
        )
    }

    fn read_file(
        &mut self,
        worktree: String,
        path: String,
    ) -> wasmtime::Result<Result<String, Error>> {
        self.ask(
            "read-file",
            json!({"worktree": worktree, "path": path}),
            text,
        )
    }

    fn https_request(&mut self, request: Request) -> wasmtime::Result<Result<Response, Error>> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        let request = net::Request {
            method: request.method,
            url: request.url,
            headers: request.headers,
            body: request.body,
        };
        let done = lock(&self.net).request(&self.network, &request, left);
        Ok(match done {
            Ok(response) => Ok(Response {
                status: response.status,
                headers: response.headers,
                body: response.body,
            }),
            Err(Refusal::Denied) => Err(Error::Denied),
            Err(Refusal::Timeout) => Err(Error::Timeout),
            Err(Refusal::Failed(why)) => Err(Error::Failed(why)),
        })
    }

    fn run(
        &mut self,
        program: String,
        args: Vec<String>,
        cwd: String,
    ) -> wasmtime::Result<Result<Output, Error>> {
        let args = json!({"program": program, "args": args, "cwd": cwd});
        self.ask("run", args, output)
    }

    fn list_agents(&mut self) -> wasmtime::Result<Result<Vec<Agent>, Error>> {
        self.ask("list-agents", json!({}), agents)
    }

    fn notify(&mut self, title: String, body: String) -> wasmtime::Result<Result<(), Error>> {
        self.ask("notify", json!({"title": title, "body": body}), nothing)
    }

    fn get_setting(&mut self, key: String) -> wasmtime::Result<Result<Option<Setting>, Error>> {
        self.ask("get-setting", json!({"key": key}), setting)
    }

    fn storage_get(&mut self, key: String) -> wasmtime::Result<Result<Option<String>, Error>> {
        self.ask("storage-get", json!({"key": key}), maybe_text)
    }

    fn storage_set(
        &mut self,
        key: String,
        value: Option<String>,
    ) -> wasmtime::Result<Result<(), Error>> {
        self.ask("storage-set", json!({"key": key, "value": value}), nothing)
    }

    fn refresh_view(&mut self, id: String) -> wasmtime::Result<Result<(), Error>> {
        self.ask("refresh-view", json!({"id": id}), nothing)
    }
}

#[cfg(test)]
mod tests;

//! The command line: `host <id> <plugin.wasm>`, `check <plugin.wasm>`, `fetch <folder>
//! <download…>`, `unpack <folder> <archive> <download…>`, `list`, `--version`. The service is the only
//! caller of all but `check`, which is what `hive plugin check` asks about a plugin's code.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::Path;

use hive::servers::Download;

use crate::fetch::{self, Fetcher};
use crate::runtime::Runtime;
use crate::serve::{Link, serve};

/// The most bytes of `plugin.wasm` (as `hive::plugins::WASM_LIMIT`).
pub const WASM_LIMIT: u64 = 32 << 20;
/// The most address space of the whole process on Linux (1 GiB): a backstop for an allocation
/// that runs away. Its memory itself (256 MiB, spike §4.6) is what the service watches, on
/// every system: address space also counts what `wasmtime` and the allocator only reserve, and a
/// linear memory that moves as it grows is mapped twice for a moment.
pub const MEMORY_LIMIT: u64 = 1_073_741_824;

const USAGE: &str = "usage: hive-plugins host <id> <plugin.wasm> | check <plugin.wasm> | \
                     fetch <folder> <format> <size> <sha256> <unpacked> <program> -- <url> | \
                     unpack <folder> <archive> <format> <size> <sha256> <unpacked> <program> -- <url> | \
                     list";

/// What caps the memory of the whole process before a plugin runs in it.
pub type Cap = fn() -> std::io::Result<()>;

/// Runs the command `args` (the program's name first) with `link` as the frames' ends and
/// `errors` as the log, a plugin within `cap` ([`limit_memory`]; a test, whose process runs others
/// too, gives its own) and what is downloaded by `fetcher`; the process's exit code: 0 done, 1 a
/// problem, 2 a bad command.
pub fn run(
    args: Vec<OsString>,
    link: Link,
    errors: &mut dyn Write,
    (cap, fetcher): (Cap, &Fetcher),
) -> u8 {
    let args: Vec<&str> = (args.iter().skip(1))
        .map(|arg| arg.to_str().unwrap_or(""))
        .collect();
    let (code, said) = match args.as_slice() {
        ["--version"] => (0, env!("CARGO_PKG_VERSION").to_owned()),
        ["check", wasm] => match load(Path::new(wasm)) {
            Ok(_) => (0, "ok".to_owned()),
            Err(why) => (1, why),
        },
        ["host", id, wasm] => match host(Path::new(wasm), link, cap) {
            Ok(()) => return 0,
            Err(why) => (1, format!("hive-plugins: {id}: {why}")),
        },
        ["fetch", into, download @ ..] => match Download::from_args(download) {
            Ok(download) => {
                let mut said = link.into_output();
                return fetcher.run(Path::new(into), &download, &mut said);
            }
            Err(why) => (2, format!("{why}\n{USAGE}")),
        },
        ["unpack", into, archive, download @ ..] => match Download::from_args(download) {
            Ok(download) => {
                let (into, archive) = (Path::new(into), Path::new(archive));
                return fetch::unpack(into, archive, &download, &mut link.into_output());
            }
            Err(why) => (2, format!("{why}\n{USAGE}")),
        },
        ["list"] => return fetcher.list(&mut link.into_output(), errors),
        _ => (2, USAGE.to_owned()),
    };
    // Nothing more to say if the log is gone.
    let _ = writeln!(errors, "{said}");
    code
}

/// The plugin at `wasm` served on `link`, within `cap`: never started when it cannot be set.
fn host(wasm: &Path, link: Link, cap: Cap) -> Result<(), Box<dyn std::error::Error>> {
    cap()?;
    serve(&load(wasm)?, link)?;
    Ok(())
}

/// The component at `wasm`, at most [`WASM_LIMIT`] bytes, compiled and checked.
fn load(wasm: &Path) -> Result<Runtime, String> {
    let file = std::fs::File::open(wasm).map_err(|e| format!("{}: {e}", wasm.display()))?;
    let mut bytes = Vec::new();
    file.take(WASM_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{}: {e}", wasm.display()))?;
    if bytes.len() as u64 > WASM_LIMIT {
        return Err(format!(
            "{}: larger than {WASM_LIMIT} bytes",
            wasm.display()
        ));
    }
    Runtime::new(&bytes)
}

/// The process's address space capped at [`MEMORY_LIMIT`] (or the lower limit it already has),
/// and no core dump. On Linux only: elsewhere the service's look at its memory is the limit.
#[cfg(target_os = "linux")]
pub fn limit_memory() -> std::io::Result<()> {
    use nix::sys::resource::{Resource, getrlimit, setrlimit};
    setrlimit(Resource::RLIMIT_CORE, 0, 0)?;
    let (_, hard) = getrlimit(Resource::RLIMIT_AS)?;
    let most = MEMORY_LIMIT.min(hard);
    Ok(setrlimit(Resource::RLIMIT_AS, most, most)?)
}

#[cfg(not(target_os = "linux"))]
pub fn limit_memory() -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests;

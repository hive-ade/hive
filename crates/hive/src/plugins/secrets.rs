//! A plugin's secrets (31.2g, `docs/spike/plugins.md` §5.7, Q11): a `secret` setting (an API
//! token) is kept in the macOS Keychain by the service, never in `settings.json`, and never read
//! back by the UI; a plugin reads it with `get-setting`. Each is a generic password of the
//! service `hive-plugin.<id>` and the account `<key>`, both checked to be ids, so one plugin's
//! items never name another's. The Keychain is reached through `/usr/bin/security`, the secret
//! itself only ever on its input, never in its arguments. Elsewhere (Windows is frozen, D17.0)
//! there is no store, and a secret is `unsupported`.

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use super::is_id;

/// The most bytes of a secret.
pub const SECRET_LIMIT: usize = 4096;
/// The Keychain's command line tool.
pub const SECURITY: &str = "/usr/bin/security";
/// The longest a change of a secret may take (a read takes at most what is left of its call).
pub const CHANGE_TIME: Duration = Duration::from_secs(30);
/// `security`'s exit status for an item it did not find.
const NOT_FOUND: i32 = 44;
/// How often a running `security` is looked at.
const POLL: Duration = Duration::from_millis(10);

/// Where a plugin's secrets are kept.
pub trait Secrets: Send + Sync {
    /// Plugin `plugin`'s secret `key`, if it has one, within `time` (past it: `TimedOut`).
    fn get(&self, plugin: &str, key: &str, time: Duration) -> io::Result<Option<String>>;
    /// Keeps `value` as plugin `plugin`'s secret `key`; none removes it.
    fn set(&self, plugin: &str, key: &str, value: Option<&str>) -> io::Result<()>;
}

/// The Keychain item of plugin `plugin`'s secret `key`: its service and account, both checked.
pub fn item(plugin: &str, key: &str) -> io::Result<(String, String)> {
    match is_id(plugin) && is_id(key) {
        true => Ok((format!("hive-plugin.{plugin}"), key.to_owned())),
        false => Err(io::Error::other("not a plugin's secret")),
    }
}

/// Whether `value` may be kept: 1 to [`SECRET_LIMIT`] bytes of printable ASCII (a token), so
/// `security` reads it back as written.
pub fn storable(value: &str) -> bool {
    (1..=SECRET_LIMIT).contains(&value.len()) && value.bytes().all(|b| (0x20..0x7f).contains(&b))
}

/// The Keychain, through `program` (`/usr/bin/security`).
pub struct Keychain {
    pub program: PathBuf,
}

impl Keychain {
    /// The Keychain through `program` ([`SECURITY`] on macOS), when it is there.
    pub fn found(program: PathBuf) -> Option<Self> {
        program.is_file().then_some(Self { program })
    }

    /// `security` with `args`, given `input`, its output within `time`: past it, it is killed
    /// (a locked keychain's prompt would wait for ever) and the answer is `TimedOut`.
    fn security(&self, args: &[&str], input: &[u8], time: Duration) -> io::Result<Output> {
        let mut child = Command::new(&self.program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let deadline = Instant::now() + time;
        // A pipe it never reads (it waits on a prompt) still takes a line.
        let written = (child.stdin.take()).map(|mut stdin| stdin.write_all(input));
        // Bounded by `time`.
        while child.try_wait()?.is_none() {
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(POLL);
        }
        written.unwrap_or(Ok(()))?;
        child.wait_with_output()
    }
}

/// Why `security` failed, from its error output.
fn failed(stderr: &[u8]) -> io::Error {
    let said = String::from_utf8_lossy(stderr);
    io::Error::other(format!("the Keychain: {}", super::clip(said.trim())))
}

impl Secrets for Keychain {
    fn get(&self, plugin: &str, key: &str, time: Duration) -> io::Result<Option<String>> {
        let (service, account) = item(plugin, key)?;
        let args = [
            "find-generic-password",
            "-s",
            &service,
            "-a",
            &account,
            "-w",
        ];
        let output = self.security(&args, b"", time)?;
        match output.status.code() {
            Some(0) => {
                let text = String::from_utf8_lossy(&output.stdout);
                let value = text.strip_suffix('\n').unwrap_or(&text);
                Ok(Some(value.to_owned()))
            }
            Some(NOT_FOUND) => Ok(None),
            _ => Err(failed(&output.stderr)),
        }
    }

    fn set(&self, plugin: &str, key: &str, value: Option<&str>) -> io::Result<()> {
        let (service, account) = item(plugin, key)?;
        let Some(value) = value else {
            let args = ["delete-generic-password", "-s", &service, "-a", &account];
            let output = self.security(&args, b"", CHANGE_TIME)?;
            return match output.status.code() {
                Some(0 | NOT_FOUND) => Ok(()),
                _ => Err(failed(&output.stderr)),
            };
        };
        if !storable(value) {
            return Err(io::Error::other(format!(
                "a secret is 1 to {SECRET_LIMIT} printable ASCII characters"
            )));
        }
        // On `security`'s input, never in its arguments (which any process may read): the
        // value as hexadecimal, so nothing in it is read as `security`'s own syntax.
        let hex: String = value.bytes().map(|b| format!("{b:02x}")).collect();
        let line = format!("add-generic-password -U -s {service} -a {account} -X {hex}\n");
        let output = self.security(&["-i"], line.as_bytes(), CHANGE_TIME)?;
        // `security -i` says so on its error output, whatever its status.
        match output.status.success() && output.stderr.is_empty() {
            true => Ok(()),
            false => Err(failed(&output.stderr)),
        }
    }
}

#[cfg(test)]
mod tests;

//! `hive-plugins fetch` (38.21a, `docs/spike/plugins-languages.md` §6.1): downloads the archive
//! a [`Download`] names, for the service, which does no network, then checks and unpacks it with
//! [`archive::unpack`] from the file it wrote.
//!
//! - `https` only, to [`HOSTS`] and nothing else: the address and each redirect (at most
//!   [`REDIRECTS`]) are checked before anything is asked of them, as [`crate::net`] checks a
//!   plugin's request (no user, no port, no address, a name that resolves to a global one).
//! - It stops at the size the download has, past [`TIME`], or [`STALL`] without a byte.
//! - It says how far it is on its output, one [`Said`] a line, at most one each [`EVERY`]. When
//!   nobody reads it (the service ended), it ends.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use hive::plugins::listed;
use hive::servers::{ARCHIVE, Download, FILES, HOSTS, Said, archive, failure as failed};
use hive_protocol::servers::{ServerFailure, ServerFailureKind as Kind};
use reqwest::Url;
use reqwest::blocking::Response;
use reqwest::header::LOCATION;

use crate::net::{self, Net, Refusal, spawn};

/// Unpacks the archive at `carried`, which the app carries (38.21c), as [`Fetcher::run`] does the
/// one it downloaded: copied into the folder `into` first, so nothing changes it between its check
/// against `download` and its unpacking there. Nothing is asked of the network.
pub fn unpack(into: &Path, carried: &Path, download: &Download, said: &mut dyn Write) -> u8 {
    end(copied(into, carried, download), said)
}

fn copied(into: &Path, carried: &Path, download: &Download) -> Result<u64, ServerFailure> {
    // Either way it is not the file it should be, which a click then downloads.
    let unusable = |why: &str| failed(Kind::Mismatch, format!("Hive's own copy of it {why}."));
    let mut bytes = Vec::new();
    // One byte more is already another file.
    let read =
        File::open(carried).and_then(|from| from.take(download.size + 1).read_to_end(&mut bytes));
    read.map_err(|e| unusable(&format!("cannot be read: {e}")))?;
    let mut file = made(into, download)?;
    fill(&mut file, &bytes, download)?;
    archive::unpack(&mut file, download, &into.join(FILES)).map_err(|why| match why.kind {
        Kind::Mismatch => unusable("is not the file Hive's list names"),
        _ => why,
    })
}

/// Writes the archive's `bytes` to `file`.
fn fill(file: &mut dyn Write, bytes: &[u8], download: &Download) -> Result<(), ServerFailure> {
    let written = file.write_all(bytes);
    written.map_err(|e| archive::unwritten(download, &e))
}

/// The new file the archive goes to, in the folder `into`.
fn made(into: &Path, download: &Download) -> Result<File, ServerFailure> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    let file = hive::mode::private(&mut options).open(into.join(ARCHIVE));
    file.map_err(|e| archive::unwritten(download, &e))
}

/// Says how it ended; the process's exit code.
fn end(done: Result<u64, ServerFailure>, said: &mut dyn Write) -> u8 {
    let (last, code) = match done {
        Ok(bytes) => (Said::Unpacked(bytes), 0),
        Err(why) => (Said::Failed(why), 1),
    };
    // Nobody left to tell.
    let _ = say(said, &last);
    code
}

/// The most redirects followed.
pub const REDIRECTS: usize = 5;
/// The longest a download may take.
pub const TIME: Duration = Duration::from_secs(600);
/// The longest it may go without a byte, or wait for an answer.
pub const STALL: Duration = Duration::from_secs(30);
/// How often it says how far it is.
pub const EVERY: Duration = Duration::from_millis(250);
/// How much is read at a time, and how many of those may wait to be written.
const CHUNK: usize = 64 << 10;
const WAITING: usize = 4;
/// The longest reading Hive's list may take, and the host it is on ([`listed::URL`]).
pub const LIST_TIME: Duration = Duration::from_secs(15);
pub const LIST_HOST: &str = "raw.githubusercontent.com";

/// What downloads, and its limits.
pub struct Fetcher {
    net: Net,
    time: Duration,
    stall: Duration,
    every: Duration,
}

impl Default for Fetcher {
    fn default() -> Self {
        Self::new(Net::default())
    }
}

/// Where a download is said and written.
struct Progress<'a> {
    said: &'a mut dyn Write,
    /// When it last said how far it is.
    last: Instant,
}

impl Fetcher {
    pub fn new(net: Net) -> Self {
        Self {
            net,
            time: TIME,
            stall: STALL,
            every: EVERY,
        }
    }

    /// Downloads `download` into the folder `into` (`archive`), checks it and unpacks it there
    /// (`files`), saying on `said` how it goes and how it ended; the process's exit code. What a
    /// failure leaves in `into` is the caller's to delete.
    pub fn run(&self, into: &Path, download: &Download, said: &mut dyn Write) -> u8 {
        let done = self.fetch(into, download, said);
        end(done, said)
    }

    fn fetch(
        &self,
        into: &Path,
        download: &Download,
        said: &mut dyn Write,
    ) -> Result<u64, ServerFailure> {
        let mut file = made(into, download)?;
        let deadline = Instant::now() + self.time;
        let answer = self.answer(&download.url, deadline)?;
        let last = Instant::now();
        self.write(
            answer,
            download,
            &mut file,
            (Progress { said, last }, deadline),
        )?;
        archive::unpack(&mut file, download, &into.join(FILES))
    }

    /// The answer that holds the file at `url`, after its redirects, each one checked.
    fn answer(&self, url: &str, deadline: Instant) -> Result<Response, ServerFailure> {
        let hosts = HOSTS.map(str::to_owned);
        let mut at = url.to_owned();
        // The first, then one for each redirect.
        for _ in 0..=REDIRECTS {
            let url = net::granted(&hosts, &at)
                .ok()
                .filter(|url| url.port().is_none());
            let Some(url) = url else {
                let message = "The download comes from an address Hive does not allow.";
                return Err(failed(Kind::Network, message));
            };
            // A URL `granted` passed has a domain.
            let host = url.domain().unwrap_or_default().to_owned();
            let answer = self.ask(&host, &url, deadline);
            let answer = answer.map_err(|why| self.said(&host, why))?;
            let status = answer.status();
            if status.as_u16() == 200 {
                return Ok(answer);
            }
            let next = answer.headers().get(LOCATION);
            let next = next.and_then(|next| url.join(next.to_str().ok()?).ok());
            match next.filter(|_| status.is_redirection()) {
                Some(next) => at = next.into(),
                None => {
                    let message = format!("{host} answered {}.", status.as_u16());
                    return Err(failed(Kind::Network, message));
                }
            }
        }
        let message = format!("The download was redirected more than {REDIRECTS} times.");
        Err(failed(Kind::Network, message))
    }

    /// Asks `host` for `url`, its addresses checked, within a stall's time for each step.
    fn ask(&self, host: &str, url: &Url, deadline: Instant) -> Result<Response, Refusal> {
        let addresses = self.net.lookup(host, self.wait(deadline))?;
        let client = self
            .net
            .client(host, &addresses, url, self.wait(deadline))?;
        let asked = client.get(url.clone()).send();
        // Never its address, which may be a signed one, and would push the cause out of sight.
        asked.map_err(|e| net::failure(&e.without_url()))
    }

    /// The longest to wait for the next step.
    fn wait(&self, deadline: Instant) -> Duration {
        let left = deadline.saturating_duration_since(Instant::now());
        left.min(self.stall)
    }

    /// Why `host` could not be read, for the user.
    fn said(&self, host: &str, why: Refusal) -> ServerFailure {
        let why = match why {
            Refusal::Denied => "it is on a private network".to_owned(),
            Refusal::Timeout => "it did not answer in time".to_owned(),
            Refusal::Failed(why) => why,
        };
        failed(
            Kind::Network,
            format!("Hive could not download from {host}: {why}."),
        )
    }

    /// Writes the body of `answer` to `file`, no more than `download` has.
    fn write(
        &self,
        answer: Response,
        download: &Download,
        file: &mut File,
        (mut progress, deadline): (Progress, Instant),
    ) -> Result<(), ServerFailure> {
        let mut received = 0;
        self.read(answer, deadline, &mut |chunk| {
            received += chunk.len() as u64;
            // Another file: more of it is not even written.
            if received > download.size {
                return Err(archive::mismatch());
            }
            let wrote = file.write_all(chunk);
            wrote.map_err(|e| archive::unwritten(download, &e))?;
            if chunk.is_empty() || progress.last.elapsed() >= self.every {
                progress.last = Instant::now();
                let told = say(progress.said, &Said::Received(received));
                told.map_err(|e| failed(Kind::Other, format!("Nobody waits for it: {e}")))?;
            }
            Ok(())
        })
    }

    /// Gives `each` the parts of the body of `answer` as they come, then its end, an empty one;
    /// what `each` refuses ends it. It is read on a thread of its own, so a server that sends
    /// nothing is given up on in time.
    fn read(
        &self,
        mut answer: Response,
        deadline: Instant,
        each: &mut dyn FnMut(&[u8]) -> Result<(), ServerFailure>,
    ) -> Result<(), ServerFailure> {
        let host = answer.url().domain().unwrap_or_default().to_owned();
        let (tx, rx) = mpsc::sync_channel(WAITING);
        let started = spawn(self.net.reader, move || {
            let mut chunk = vec![0; CHUNK];
            // Its end (an empty chunk), its failure, too much of it or too long ends the wait,
            // and with it this.
            while (tx.send(answer.read(&mut chunk).map(|n| chunk[..n].to_vec()))).is_ok() {}
        });
        started.map_err(|why| self.said(&host, why))?;
        loop {
            let chunk = rx.recv_timeout(self.wait(deadline));
            let chunk = chunk.map_err(|_| self.said(&host, Refusal::Timeout))?;
            let chunk = chunk.map_err(|e| self.said(&host, unread(e)))?;
            each(&chunk)?;
            if chunk.is_empty() {
                return Ok(());
            }
        }
    }

    /// Writes Hive's list of plugins ([`listed::URL`]) on `to`, just as its server has it: who
    /// reads it checks its signature. The process's exit code; why it failed is a line on `errors`,
    /// with nothing on `to`.
    pub fn list(&self, to: &mut dyn Write, errors: &mut dyn Write) -> u8 {
        let done = self.listed().and_then(|list| {
            let wrote = to.write_all(&list).and_then(|()| to.flush());
            wrote.map_err(|e| failed(Kind::Other, format!("Nobody waits for it: {e}")))
        });
        let Err(why) = done else {
            return 0;
        };
        // Nobody left to tell, else.
        let line = serde_json::to_string(&why).unwrap_or_default();
        let _ = writeln!(errors, "{line}");
        1
    }

    /// The list, all of it within [`LIST_TIME`] and [`listed::LIMIT`]: from its one address, whose
    /// host is asked nothing else, and no redirect followed.
    fn listed(&self) -> Result<Vec<u8>, ServerFailure> {
        let deadline = Instant::now() + self.time.min(LIST_TIME);
        let hosts = [LIST_HOST.to_owned()];
        let url = net::granted(&hosts, listed::URL);
        let url = url.map_err(|why| self.said(LIST_HOST, why))?;
        let answer = self.ask(LIST_HOST, &url, deadline);
        let answer = answer.map_err(|why| self.said(LIST_HOST, why))?;
        let status = answer.status().as_u16();
        if status != 200 {
            let message = format!("{LIST_HOST} answered {status}.");
            return Err(failed(Kind::Network, message));
        }
        let mut list = Vec::new();
        self.read(answer, deadline, &mut |chunk| {
            list.extend_from_slice(chunk);
            let right = list.len() <= listed::LIMIT;
            let large = || failed(Kind::Mismatch, format!("{}.", listed::Refused::TooLarge));
            right.then_some(()).ok_or_else(large)
        })?;
        Ok(list)
    }
}

/// Why the body could not be read, without its address.
fn unread(error: std::io::Error) -> Refusal {
    (error.downcast::<reqwest::Error>())
        .map_or_else(net::read_failure, |e| net::failure(&e.without_url()))
}

/// One line of the output.
fn say(to: &mut dyn Write, said: &Said) -> std::io::Result<()> {
    let line = serde_json::to_string(said)?;
    writeln!(to, "{line}")?;
    to.flush()
}

#[cfg(test)]
pub(crate) mod tests;

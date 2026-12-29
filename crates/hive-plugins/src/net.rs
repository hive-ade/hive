//! `https-request` (31.2g, `docs/spike/plugins.md` §6, Q6): the plugin's requests, made by this
//! process so the service never does network. Every request is held to the call's `network`
//! grant and the spike's limits, and never reaches this machine or its network:
//!
//! - `https` only, to a host one of the granted patterns names (`api.github.com`, or
//!   `*.sentry.io` for one label before `sentry.io`); never an address or a user in the URL.
//! - The name is looked up here ([`Resolve`]), and refused when **any** of its addresses is not
//!   a global one ([`is_global`]: loopback, private, link-local, unique-local, shared, multicast,
//!   reserved, documentation, or a global-looking IPv6 address that carries a private IPv4 one);
//!   then the connection goes to those checked addresses only, so a second lookup cannot rebind
//!   the name.
//! - No redirect is followed (the plugin gets the `3xx`), no cookie kept, no proxy used.
//! - At most [`RATE`] requests a second, [`HEADERS`] headers, a body of [`REQUEST_LIMIT`] bytes
//!   and an answer of [`RESPONSE_LIMIT`], all of it (the lookup, the connection and every byte of
//!   the answer) within one deadline: [`TIME_LIMIT`] or what is left of the call, whichever is
//!   first.

use std::collections::VecDeque;
use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use reqwest::blocking::Client;
use reqwest::{Certificate, Method, Url};

/// The most bytes of a request's body (1 MiB).
pub const REQUEST_LIMIT: usize = 1 << 20;
/// The most bytes of a response's body (8 MiB).
pub const RESPONSE_LIMIT: u64 = 8 << 20;
/// The longest a request may take, at most.
pub const TIME_LIMIT: Duration = Duration::from_secs(30);
/// The most requests within a second.
pub const RATE: usize = 10;
/// The most headers of a request, and of a response passed on.
pub const HEADERS: usize = 64;
/// The most bytes of a header's name, and of its value.
pub const HEADER_NAME: usize = 256;
pub const HEADER_VALUE: usize = 8192;
/// The most bytes of a URL.
pub const URL_LIMIT: usize = 8192;
/// The methods a plugin may use.
pub const METHODS: [(&str, Method); 7] = [
    ("GET", Method::GET),
    ("HEAD", Method::HEAD),
    ("POST", Method::POST),
    ("PUT", Method::PUT),
    ("PATCH", Method::PATCH),
    ("DELETE", Method::DELETE),
    ("OPTIONS", Method::OPTIONS),
];
/// Headers the client sets itself, or that would change how the connection is used; and every
/// `proxy-*` one.
const OWN_HEADERS: [&str; 8] = [
    "host",
    "content-length",
    "transfer-encoding",
    "connection",
    "keep-alive",
    "upgrade",
    "te",
    "trailer",
];
/// The stack of the threads that look up a name and read an answer.
pub const STACK: usize = 256 << 10;
/// How much of an answer is read at a time.
const CHUNK: usize = 64 << 10;

/// A plugin's request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// What the server answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// Why a request was not made, or did not end well.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Not granted: not `https`, a host no pattern names, an address, a name that resolves
    /// to a private address.
    Denied,
    /// Past its time.
    Timeout,
    /// Why it failed.
    Failed(String),
}

/// How names are looked up and where a checked address is reached. The system's in use; a
/// test's reaches its own server at a checked address, without weakening the check.
pub trait Resolve: Send + Sync {
    /// The addresses of `host`.
    fn lookup(&self, host: &str) -> std::io::Result<Vec<IpAddr>>;
    /// Where a connection to the checked address `ip` goes.
    fn route(&self, ip: IpAddr) -> IpAddr {
        ip
    }
    /// The port a connection to `port` goes to.
    fn port(&self, port: u16) -> u16 {
        port
    }
    /// The only roots of trust, when not the system's.
    fn roots(&self) -> Option<Vec<Certificate>> {
        None
    }
}

/// The system's resolver.
pub struct System;

impl Resolve for System {
    fn lookup(&self, host: &str) -> std::io::Result<Vec<IpAddr>> {
        let found = (host, 443).to_socket_addrs()?;
        Ok(found.map(|at| at.ip()).collect())
    }
}

/// The requests of one process.
pub struct Net {
    resolve: Arc<dyn Resolve>,
    /// When the last requests were made, at most [`RATE`].
    made: VecDeque<Instant>,
    /// The stack of the thread that reads an answer ([`STACK`]; a test's may be one no system
    /// gives).
    pub(crate) reader: usize,
}

impl Default for Net {
    fn default() -> Self {
        Self::new(Arc::new(System))
    }
}

/// Whether `host` (lower case, as a URL has it) is one `pattern` names: the same name, or
/// for `*.<rest>` one label before `<rest>`.
pub fn matches(pattern: &str, host: &str) -> bool {
    match pattern.strip_prefix("*.") {
        Some(rest) => host
            .strip_suffix(rest)
            .and_then(|label| label.strip_suffix('.'))
            .is_some_and(|label| !label.is_empty() && !label.contains('.')),
        None => pattern == host,
    }
}

/// Whether `ip` is an address of the public internet: none of this machine, its networks, a
/// multicast group or a reserved range (Q6).
pub fn is_global(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => global_v4(v4),
        IpAddr::V6(v6) => global_v6(v6),
    }
}

fn global_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    let local = a == 0 // "this network"
        || a == 10
        || a == 127
        || (a == 100 && (64..128).contains(&b)) // shared (CGNAT)
        || (a == 169 && b == 254) // link-local
        || (a == 172 && (16..32).contains(&b))
        || (a == 192 && b == 168);
    let special = (a == 192 && b == 0 && c == 0) // IETF protocol assignments
        || (a == 192 && b == 0 && c == 2) // documentation
        || (a == 192 && b == 88 && c == 99) // 6to4 relays
        || (a == 198 && (18..20).contains(&b)) // benchmarking
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113)
        || a >= 224; // multicast, reserved, broadcast
    !local && !special
}

fn global_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    // NAT64's well-known prefix carries an IPv4 address: as good as that one.
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return global_v4(embedded(&s[6..8]));
    }
    // 6to4 carries one too, in the next 32 bits.
    if s[0] == 0x2002 {
        return global_v4(embedded(&s[1..3]));
    }
    // Global unicast is 2000::/3; within it, the IETF's protocol assignments (Teredo among
    // them), documentation (2001:db8::/32, 3fff::/20) are not.
    let unicast = s[0] & 0xe000 == 0x2000;
    let protocol = s[0] == 0x2001 && s[1] < 0x200;
    let documentation = (s[0] == 0x2001 && s[1] == 0xdb8) || (s[0] == 0x3fff && s[1] < 0x1000);
    unicast && !protocol && !documentation
}

/// The IPv4 address in two segments.
fn embedded(two: &[u16]) -> Ipv4Addr {
    let [a, b] = two[0].to_be_bytes();
    let [c, d] = two[1].to_be_bytes();
    Ipv4Addr::new(a, b, c, d)
}

impl Net {
    pub fn new(resolve: Arc<dyn Resolve>) -> Self {
        Self {
            resolve,
            made: VecDeque::new(),
            reader: STACK,
        }
    }

    /// `request`, granted the hosts of `network`, within `left` (what is left of the call).
    pub fn request(
        &mut self,
        network: &[String],
        request: &Request,
        left: Duration,
    ) -> Result<Response, Refusal> {
        let url = granted(network, &request.url)?;
        let method = check(request)?;
        // One deadline for the lookup, the connection and the whole answer.
        let deadline = Instant::now() + left.min(TIME_LIMIT);
        remaining(deadline)?;
        self.count(Instant::now())?;
        // A URL `granted` passed has a domain.
        let host = url.domain().unwrap_or_default().to_owned();
        let addresses = self.lookup(&host, remaining(deadline)?)?;
        let client = self.client(&host, &addresses, &url, remaining(deadline)?)?;
        send(&client, (method, request, url), (deadline, self.reader))
    }

    /// One more request at `now`, unless [`RATE`] were made within the second before.
    fn count(&mut self, now: Instant) -> Result<(), Refusal> {
        let second = Duration::from_secs(1);
        while (self.made.front()).is_some_and(|at| now.duration_since(*at) >= second) {
            self.made.pop_front();
        }
        if self.made.len() >= RATE {
            return Err(Refusal::Failed(format!(
                "more than {RATE} requests in a second"
            )));
        }
        self.made.push_back(now);
        Ok(())
    }

    /// The addresses of `host`, every one of them global, within `time`.
    pub(crate) fn lookup(&self, host: &str, time: Duration) -> Result<Vec<IpAddr>, Refusal> {
        let (tx, rx) = mpsc::channel();
        let (resolve, name) = (self.resolve.clone(), host.to_owned());
        // A lookup cannot be stopped: one that hangs is left behind, its answer dropped.
        spawn(STACK, move || drop(tx.send(resolve.lookup(&name))))?;
        let found = rx.recv_timeout(time).map_err(|_| Refusal::Timeout)?;
        let found = found.map_err(|e| Refusal::Failed(format!("{host}: {e}")))?;
        if found.is_empty() {
            return Err(Refusal::Failed(format!("{host} has no address")));
        }
        match found.iter().all(|ip| is_global(*ip)) {
            true => Ok(found),
            false => Err(Refusal::Denied),
        }
    }

    /// A client that reaches `host` only at `addresses` (checked), within `time`.
    pub(crate) fn client(
        &self,
        host: &str,
        addresses: &[IpAddr],
        url: &Url,
        time: Duration,
    ) -> Result<Client, Refusal> {
        let port = self
            .resolve
            .port(url.port_or_known_default().unwrap_or(443));
        let routed: Vec<SocketAddr> = (addresses.iter())
            .map(|ip| SocketAddr::new(self.resolve.route(*ip), port))
            .collect();
        let builder = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .timeout(time)
            .connect_timeout(time)
            .user_agent(concat!("Hive-plugins/", env!("CARGO_PKG_VERSION")))
            .resolve_to_addrs(host, &routed);
        let builder = match self.resolve.roots() {
            Some(roots) => builder.tls_certs_only(roots),
            None => builder,
        };
        // The process's own TLS: once, and the same every time. rustls' default provider,
        // aws-lc-rs, offers a post-quantum key exchange first (X25519MLKEM768); ring's has none.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        builder.build().map_err(failed)
    }
}

/// `url`, when it is `https` to a host `network` names, with no user and no address.
pub(crate) fn granted(network: &[String], url: &str) -> Result<Url, Refusal> {
    if url.len() > URL_LIMIT {
        return Err(Refusal::Failed(format!(
            "the URL is longer than {URL_LIMIT} bytes"
        )));
    }
    let url = Url::parse(url).map_err(|e| Refusal::Failed(format!("not a URL: {e}")))?;
    // An address (`127.1` and `0x7f.1` read as one) has no domain.
    let named = (url.domain()).is_some_and(|host| network.iter().any(|p| matches(p, host)));
    let plain = url.username().is_empty() && url.password().is_none();
    match url.scheme() == "https" && named && plain {
        true => Ok(url),
        false => Err(Refusal::Denied),
    }
}

/// What is left until `deadline`; nothing left is a timeout.
fn remaining(deadline: Instant) -> Result<Duration, Refusal> {
    let left = deadline.saturating_duration_since(Instant::now());
    match left.is_zero() {
        true => Err(Refusal::Timeout),
        false => Ok(left),
    }
}

/// Runs `work` on a thread of its own with a stack of `stack` bytes; why not, when the system
/// would not start one.
pub fn spawn(stack: usize, work: impl FnOnce() + Send + 'static) -> Result<(), Refusal> {
    let started = std::thread::Builder::new().stack_size(stack).spawn(work);
    started
        .map(drop)
        .map_err(|e| Refusal::Failed(format!("no thread: {e}")))
}

/// `request`'s method, when it and its headers and body are within the limits.
fn check(request: &Request) -> Result<Method, Refusal> {
    let failed = |why: String| Err(Refusal::Failed(why));
    let method = METHODS.iter().find(|(name, _)| *name == request.method);
    let Some((_, method)) = method else {
        return failed(format!("{:?} is not a method Hive sends", request.method));
    };
    if request.body.len() > REQUEST_LIMIT {
        return failed(format!("the body is larger than {REQUEST_LIMIT} bytes"));
    }
    if request.headers.len() > HEADERS {
        return failed(format!("more than {HEADERS} headers"));
    }
    for (name, value) in &request.headers {
        if name.len() > HEADER_NAME || value.len() > HEADER_VALUE {
            return failed(format!(
                "a header longer than {HEADER_NAME} bytes or with a value longer than {HEADER_VALUE}"
            ));
        }
        let lower = name.to_ascii_lowercase();
        if OWN_HEADERS.contains(&lower.as_str()) || lower.starts_with("proxy-") {
            return failed(format!("the header {name:?} is Hive's to set"));
        }
    }
    Ok(method.clone())
}

/// Sends `request` (as `method`, to `url`) with `client`, and reads the answer within its limits
/// by `deadline`.
fn send(
    client: &Client,
    (method, request, url): (Method, &Request, Url),
    (deadline, reader): (Instant, usize),
) -> Result<Response, Refusal> {
    let mut builder = client.request(method, url).body(request.body.clone());
    for (name, value) in &request.headers {
        builder = builder.header(name, value);
    }
    let built = builder.build().map_err(failed)?;
    let answer = client.execute(built).map_err(|e| failure(&e))?;
    let status = answer.status().as_u16();
    let headers = (answer.headers().iter())
        .take(HEADERS)
        .map(|(name, value)| {
            let value = String::from_utf8_lossy(value.as_bytes());
            let value: String = value.chars().take(HEADER_VALUE).collect();
            (name.as_str().to_owned(), value)
        })
        .collect();
    let body = body(answer, deadline, reader)?;
    Ok(Response {
        status,
        headers,
        body,
    })
}

/// The body of `answer`, at most [`RESPONSE_LIMIT`] bytes, all of it by `deadline`. It is read
/// on a thread of its own (with a stack of `stack` bytes) that hands each chunk over: the client's
/// own timeout counts each read on its own, so a server that trickles one byte at a time would
/// hold it far past the deadline.
fn body(
    mut answer: reqwest::blocking::Response,
    deadline: Instant,
    stack: usize,
) -> Result<Vec<u8>, Refusal> {
    let (tx, rx) = mpsc::channel();
    spawn(stack, move || {
        let mut chunk = vec![0; CHUNK];
        // Until nobody waits for more: its end (an empty chunk), its failure or the deadline
        // ends the wait, and with it this.
        while (tx.send(answer.read(&mut chunk).map(|n| chunk[..n].to_vec()))).is_ok() {}
    })?;
    let mut body = Vec::new();
    loop {
        let chunk = rx.recv_timeout(remaining(deadline)?);
        let chunk = chunk.map_err(|_| Refusal::Timeout)?.map_err(read_failure)?;
        if chunk.is_empty() {
            return Ok(body);
        }
        body.extend_from_slice(&chunk);
        if body.len() as u64 > RESPONSE_LIMIT {
            return Err(Refusal::Failed(format!(
                "the response is larger than {RESPONSE_LIMIT} bytes"
            )));
        }
    }
}

/// Why reading an answer failed: the client's own error, inside the reader's.
pub(crate) fn read_failure(error: std::io::Error) -> Refusal {
    let inner = error
        .get_ref()
        .and_then(|e| e.downcast_ref::<reqwest::Error>());
    inner.map_or(Refusal::Failed(said(&error)), failure)
}

/// [`failure`] of an error given away (for `map_err`).
fn failed(error: reqwest::Error) -> Refusal {
    failure(&error)
}

/// A client's error: a timeout, or why it failed.
pub(crate) fn failure(error: &reqwest::Error) -> Refusal {
    match error.is_timeout() {
        true => Refusal::Timeout,
        false => Refusal::Failed(said(error)),
    }
}

/// `error` with its causes, on one line.
fn said(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(next) = cause {
        text.push_str(": ");
        text.push_str(&next.to_string());
        cause = next.source();
    }
    crate::runtime::one_line(&text)
}

#[cfg(test)]
mod tests;

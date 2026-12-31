//! A local `https` server for the `network` tests (31.2g), on `127.0.0.1` with a certificate
//! for `api.plugin.test`, and for the hosts `fetch` reads from (38.21a, 39.12f), signed by a test CA
//! only these tests trust (`tests/fixtures/tls-*.pem`, made once with `openssl` for 100 years;
//! the CA's key was not kept). A loopback server is just what
//! `https-request` refuses, so the tests reach it through a resolver of their own
//! ([`Routed`]) that names a global address, which the check passes, and routes the
//! connection to the server: the check itself stays as it is.
//!
//! Each connection is answered with what `answer` makes of its request, as raw bytes, so a test
//! can send a redirect or a huge body; after [`TRICKLE`] in them, the rest goes one byte every
//! 300 ms.
//!
//! The server has aws-lc-rs as its own provider and installs none for the process, so the
//! provider a client uses is the one `net` installs; each request keeps the key exchange its
//! connection agreed on.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::sync::{Arc, Mutex};

use rustls::NamedGroup;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};

/// The first name the certificate is for.
pub const HOST: &str = "api.plugin.test";
/// Where an answer starts to trickle: one byte every 300 ms.
pub const TRICKLE: &[u8] = b"<trickle>";

/// A global address the test resolver gives for any name.
pub const GLOBAL: IpAddr = IpAddr::V4(Ipv4Addr::new(93, 184, 215, 14));

const CA: &[u8] = include_bytes!("../fixtures/tls-ca.pem");
const CERT: &[u8] = include_bytes!("../fixtures/tls-server.pem");
const KEY: &[u8] = include_bytes!("../fixtures/tls-server.key");

/// A request as the server read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    /// `GET /path HTTP/1.1`.
    pub line: String,
    /// Lower-case names.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// The key exchange the connection agreed on.
    pub group: Option<NamedGroup>,
}

/// The server: its port, and every request it read.
pub struct Server {
    pub port: u16,
    pub seen: Arc<Mutex<Vec<Seen>>>,
}

/// The test CA, as `reqwest` takes it.
pub fn ca() -> reqwest::Certificate {
    reqwest::Certificate::from_pem(CA).unwrap()
}

/// A server answering each request with `answer`'s bytes, until the test ends.
pub fn serve(answer: impl Fn(&Seen) -> Vec<u8> + Send + Sync + 'static) -> Server {
    let chain = vec![CertificateDer::from_pem_slice(CERT).unwrap()];
    let key = PrivateKeyDer::from_pem_slice(KEY).unwrap();
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .unwrap();
    let config = Arc::new(config);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (kept, answer) = (seen.clone(), Arc::new(answer));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (config, kept, answer) = (config.clone(), kept.clone(), answer.clone());
            std::thread::spawn(move || {
                let tls = rustls::ServerConnection::new(config).unwrap();
                let mut stream = rustls::StreamOwned::new(tls, stream);
                // A client that gives up mid-way ends only its own connection.
                let Some(mut request) = read(&mut stream) else {
                    return;
                };
                request.group = (stream.conn.negotiated_key_exchange_group()).map(|g| g.name());
                kept.lock().unwrap().push(request.clone());
                let bytes = answer(&request);
                let at = bytes.windows(TRICKLE.len()).position(|w| w == TRICKLE);
                let (first, rest) = match at {
                    Some(at) => (&bytes[..at], &bytes[at + TRICKLE.len()..]),
                    None => (&bytes[..], &[][..]),
                };
                let _ = stream.write_all(first);
                let _ = stream.flush();
                for byte in rest {
                    std::thread::sleep(std::time::Duration::from_millis(300));
                    let _ = stream.write_all(&[*byte]);
                    let _ = stream.flush();
                }
                stream.conn.send_close_notify();
                let _ = stream.flush();
            });
        }
    });
    Server { port, seen }
}

/// The request on `stream`: its head, then as many bytes as its `content-length`.
fn read(stream: &mut impl Read) -> Option<Seen> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut headers = Vec::new();
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).ok()?;
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        let (name, value) = header.split_once(':')?;
        headers.push((name.to_ascii_lowercase(), value.trim().to_owned()));
    }
    let length = (headers.iter())
        .find(|(name, _)| name == "content-length")
        .map_or(0, |(_, value)| value.parse().unwrap_or(0));
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    let line = line.trim_end().to_owned();
    Some(Seen {
        line,
        headers,
        body,
        group: None,
    })
}

/// An answer of `status` with `headers` and `body`.
pub fn answer(status: &str, headers: &[(&str, &str)], body: &[u8]) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\n", body.len());
    for (name, value) in headers {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    out.push_str("connection: close\r\n\r\n");
    let mut out = out.into_bytes();
    out.extend_from_slice(body);
    out
}

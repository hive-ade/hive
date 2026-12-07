//! The Language Server Protocol's framing (30.2a, spike §6.3): `Content-Length` headers, then
//! a JSON body. A server's output is untrusted: a header past [`MAX_HEADER`] bytes, a length past
//! [`MAX_MESSAGE`], a header with no length or a body that is not JSON breaks the stream, and
//! the server is dropped as broken.

use std::io;

use bytes::{Buf, BufMut, BytesMut};
use serde_json::Value;
use tokio_util::codec::{Decoder, Encoder};

/// The largest message a server may send (spike §6.3).
pub const MAX_MESSAGE: usize = 16 << 20;
/// The most bytes of one message's headers.
const MAX_HEADER: usize = 8 * 1024;
/// Where the headers end.
const END: &[u8] = b"\r\n\r\n";

/// Reads and writes LSP messages.
#[derive(Debug, Default)]
pub struct Codec;

/// Why a server's output broke the stream.
fn broken(why: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why.into())
}

/// The `Content-Length` of `header` (the lines before the blank one).
fn length(header: &[u8]) -> io::Result<usize> {
    let text = std::str::from_utf8(header).map_err(|_| broken("a header that is not text"))?;
    let value = text.split("\r\n").find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case("content-length")
            .then_some(value.trim())
    });
    let value = value.ok_or_else(|| broken("a message with no Content-Length"))?;
    let length = value
        .parse::<usize>()
        .map_err(|_| broken("a Content-Length that is not a number"))?;
    if length > MAX_MESSAGE {
        return Err(broken(format!(
            "a message of {length} bytes, over the {} MiB a server may send",
            MAX_MESSAGE >> 20
        )));
    }
    Ok(length)
}

impl Decoder for Codec {
    type Item = Value;
    type Error = io::Error;

    fn decode(&mut self, src: &mut BytesMut) -> io::Result<Option<Value>> {
        let Some(end) = src.windows(END.len()).position(|w| w == END) else {
            if src.len() > MAX_HEADER {
                return Err(broken("headers longer than 8 KiB"));
            }
            return Ok(None);
        };
        if end > MAX_HEADER {
            return Err(broken("headers longer than 8 KiB"));
        }
        let length = length(&src[..end])?;
        let start = end + END.len();
        if src.len() < start + length {
            return Ok(None);
        }
        src.advance(start);
        let body = src.split_to(length);
        serde_json::from_slice(&body)
            .map(Some)
            .map_err(|_| broken("a message that is not JSON"))
    }
}

/// A message's JSON text, written with its header.
impl Encoder<String> for Codec {
    type Error = io::Error;

    fn encode(&mut self, body: String, dst: &mut BytesMut) -> io::Result<()> {
        dst.put_slice(format!("Content-Length: {}\r\n\r\n", body.len()).as_bytes());
        dst.put_slice(body.as_bytes());
        Ok(())
    }
}

/// The `file://` URI of the absolute path `path`, each byte but the unreserved ones and `/`
/// percent-encoded.
pub fn uri(path: &str) -> String {
    let mut out = String::from("file://");
    for byte in path.bytes() {
        let plain = byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte);
        if plain {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The absolute path a server's `file://` URI names (an empty or `localhost` host), its
/// percent-encoded bytes decoded; `None` for any other URI, a bad escape, a NUL, or a path that
/// is not UTF-8 (the app could not name it back).
pub fn path(uri: &str) -> Option<std::path::PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let mut bytes = Vec::with_capacity(rest.len());
    let mut input = rest.bytes();
    while let Some(byte) = input.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let hex = [input.next()?, input.next()?];
        if !hex.iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        bytes.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
    }
    let text = String::from_utf8(bytes).ok()?;
    (!text.contains('\0')).then(|| text.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(bytes: &[u8]) -> io::Result<Option<Value>> {
        Codec.decode(&mut BytesMut::from(bytes))
    }

    #[test]
    fn a_message_is_read_once_whole_and_written_back_the_same() {
        let mut buf = BytesMut::new();
        let message = serde_json::json!({"jsonrpc": "2.0", "id": 1, "result": null});
        Codec.encode(message.to_string(), &mut buf).unwrap();
        let body = message.to_string();
        assert_eq!(
            buf,
            format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes()
        );
        let mut half = BytesMut::from(&buf[..buf.len() - 1]);
        assert_eq!(Codec.decode(&mut half).unwrap(), None);
        half.extend_from_slice(&buf[buf.len() - 1..]);
        half.extend_from_slice(b"Content-");
        assert_eq!(Codec.decode(&mut half).unwrap(), Some(message));
        assert_eq!(&half[..], b"Content-");
        // A short one too.
        let mut short = BytesMut::new();
        Codec.encode("null".to_owned(), &mut short).unwrap();
        assert_eq!(&short[..], b"Content-Length: 4\r\n\r\nnull");
        // Any case, other headers too, spaces around the value.
        let read = decode(b"content-type: x\r\nCONTENT-LENGTH:  2 \r\n\r\n{}").unwrap();
        assert_eq!(read, Some(serde_json::json!({})));
    }

    #[test]
    fn headers_and_bodies_past_their_limits_break_the_stream() {
        let header = vec![b'x'; MAX_HEADER + 1];
        let err = decode(&header).unwrap_err();
        assert_eq!(err.to_string(), "headers longer than 8 KiB");
        // Exactly at the limit (8 KiB), still waiting for the end.
        assert_eq!(decode(&header[1..]).unwrap(), None);
        assert_eq!(decode(&[b'x'; 8192]).unwrap(), None);
        let mut long = vec![b'x'; MAX_HEADER + 1];
        long.extend_from_slice(b"\r\n\r\n{}");
        let err = decode(&long).unwrap_err();
        assert_eq!(err.to_string(), "headers longer than 8 KiB");
        let mut at = vec![b' '; MAX_HEADER - 19];
        at.extend_from_slice(b"\r\nContent-Length: 2\r\n\r\n{}");
        let fits = BytesMut::from(&at[..]);
        assert_eq!(fits.windows(4).position(|w| w == END), Some(MAX_HEADER));
        assert!(decode(&at).unwrap().is_some());
        let over = format!("Content-Length: {}\r\n\r\n", MAX_MESSAGE + 1);
        let err = decode(over.as_bytes()).unwrap_err();
        assert_eq!(
            err.to_string(),
            "a message of 16777217 bytes, over the 16 MiB a server may send"
        );
        // The largest one is waited for.
        let most = format!("Content-Length: {MAX_MESSAGE}\r\n\r\n");
        assert_eq!(decode(most.as_bytes()).unwrap(), None);
        for (bytes, why) in [
            (
                &b"Content-Type: x\r\n\r\n{}"[..],
                "a message with no Content-Length",
            ),
            (
                b"Content-Length: two\r\n\r\n{}",
                "a Content-Length that is not a number",
            ),
            (b"Content-Length: 2\r\n\r\n{]", "a message that is not JSON"),
            (
                b"Content-Length: \xff\r\n\r\n{}",
                "a header that is not text",
            ),
            (
                b"Content-Length\r\n\r\n{}",
                "a message with no Content-Length",
            ),
        ] {
            assert_eq!(decode(bytes).unwrap_err().to_string(), why);
        }
    }

    #[test]
    fn uris_encode_every_byte_a_path_may_hold_but_the_plain_ones() {
        assert_eq!(uri("/r/src/a-b_c.~d.rs"), "file:///r/src/a-b_c.~d.rs");
        assert_eq!(uri("/r/my file#1%é"), "file:///r/my%20file%231%25%C3%A9");
    }

    #[test]
    fn a_file_uri_is_its_absolute_path_decoded_and_anything_else_none() {
        let path = |uri: &str| path(uri).map(|p| p.to_string_lossy().into_owned());
        let odd = "/r/my file#1%é";
        assert_eq!(path(&uri(odd)).as_deref(), Some(odd));
        assert_eq!(path("file:///a/b").as_deref(), Some("/a/b"));
        assert_eq!(path("file:///a%2fb").as_deref(), Some("/a/b"));
        assert_eq!(path("file://localhost/a").as_deref(), Some("/a"));
        for not in [
            "file://host/a",
            "file:a",
            "http:///a",
            "file:///a%2",
            "file:///a%zz",
            "file:///a%+1",
            "file:///a%00b",
            "file:///%FF",
            "file://",
            "",
        ] {
            assert_eq!(path(not), None, "{not}");
        }
    }
}

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use hive::servers::{Format, Get};
use sha2::{Digest, Sha256};

use super::*;
use crate::bounded;
use crate::https::{self, GLOBAL, Seen, Server, TRICKLE, answer, serve};
use crate::net::Resolve;

const REGISTRY: &str = "https://registry.npmjs.org/a/-/a-1.tgz";
const RELEASE: &str = "https://github.com/a/b/releases/download/v1/x.gz";
const ASSETS: &str = "https://release-assets.githubusercontent.com/x?sig=secret";

/// Every name resolves to `ip`, and a connection goes to the test's server at `port`: the first
/// `served` of them; then to a port nobody listens on.
struct Routed {
    ip: IpAddr,
    port: u16,
    served: AtomicUsize,
}

impl Resolve for Routed {
    fn lookup(&self, _: &str) -> std::io::Result<Vec<IpAddr>> {
        Ok(vec![self.ip])
    }

    fn route(&self, _: IpAddr) -> IpAddr {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    }

    fn port(&self, _: u16) -> u16 {
        let left = self.served.fetch_sub(1, Ordering::Relaxed);
        if left == 0 { 1 } else { self.port }
    }

    fn roots(&self) -> Option<Vec<reqwest::Certificate>> {
        Some(vec![https::ca()])
    }
}

pub(crate) fn fetcher(server: &Server, ip: IpAddr) -> Fetcher {
    fetcher_of(server, ip, usize::MAX)
}

/// [`fetcher`] whose connections past the first `served` are refused.
fn fetcher_of(server: &Server, ip: IpAddr, served: usize) -> Fetcher {
    let routed = Routed {
        ip,
        port: server.port,
        served: AtomicUsize::new(served),
    };
    Fetcher {
        every: Duration::ZERO,
        ..Fetcher::new(Net::new(Arc::new(routed)))
    }
}

/// The program `text`, as a `gz`.
fn gz(text: &[u8]) -> Vec<u8> {
    let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    out.write_all(text).unwrap();
    out.finish().unwrap()
}

fn sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn download(url: &str, bytes: &[u8]) -> Download {
    Download::try_from(Get {
        url: url.into(),
        format: Format::Gz,
        size: bytes.len() as u64,
        unpacked: 1 << 20,
        sha256: sha256(bytes),
        program: "server".into(),
        team: None,
    })
    .unwrap()
}

/// What `fetcher` said of `download`, its exit code and the folder it worked in.
fn run(fetcher: &Fetcher, download: &Download) -> (Vec<Said>, u8, tempfile::TempDir) {
    let tmp = tempfile::tempdir().unwrap();
    let mut out = Vec::new();
    let code = fetcher.run(tmp.path(), download, &mut out);
    let text = String::from_utf8(out).unwrap();
    let said = text.lines().map(|line| serde_json::from_str(line).unwrap());
    (said.collect(), code, tmp)
}

/// Why `download` failed: said last, with a failure's exit code.
fn why(fetcher: &Fetcher, download: &Download) -> ServerFailure {
    let (mut said, code, _tmp) = run(fetcher, download);
    assert_eq!(code, 1);
    let last = said.pop();
    let Some(Said::Failed(why)) = last else {
        panic!("not a failure: {last:?}");
    };
    why
}

fn network(message: &str) -> ServerFailure {
    failed(Kind::Network, message)
}

fn host_of(seen: &Seen) -> String {
    let host = seen.headers.iter().find(|(name, _)| name == "host");
    host.unwrap().1.clone()
}

/// A server that redirects from GitHub to its files' host, and answers `body` there.
fn github(body: Vec<u8>) -> Server {
    serve(move |seen| match host_of(seen).as_str() {
        "github.com" => answer("302 Found", &[("location", ASSETS)], b""),
        _ => answer("200 OK", &[], &body),
    })
}

#[test]
fn a_release_is_downloaded_through_its_redirect_checked_and_unpacked() {
    bounded(|| {
        let body = gz(b"#!program");
        let server = github(body.clone());
        let download = download(RELEASE, &body);
        let (said, code, tmp) = run(&fetcher(&server, GLOBAL), &download);
        assert_eq!(code, 0);
        assert_eq!(said.last(), Some(&Said::Unpacked(9)));
        // How far it was, up to all of it.
        let received = Said::Received(body.len() as u64);
        assert_eq!(said[said.len() - 2], received);
        let program = std::fs::read(tmp.path().join("files/server")).unwrap();
        assert_eq!(program, b"#!program");

        // Each asked only for the file: no cookie, no referrer, no credentials.
        let seen = server.seen.lock().unwrap().clone();
        let asked: Vec<_> = seen.iter().map(|s| (host_of(s), s.line.clone())).collect();
        let line = |path: &str| format!("GET {path} HTTP/1.1");
        let assets = "release-assets.githubusercontent.com";
        let expected = [
            ("github.com", line("/a/b/releases/download/v1/x.gz")),
            (assets, line("/x?sig=secret")),
        ];
        assert_eq!(asked, expected.map(|(host, line)| (host.to_owned(), line)));
        for request in seen {
            let names = request.headers.into_iter().map(|(name, _)| name);
            let mut names: Vec<_> = names.collect();
            names.sort();
            assert_eq!(names, ["accept", "host", "user-agent"]);
        }
    });
}

#[test]
fn progress_is_said_no_more_often_than_it_should() {
    bounded(|| {
        let body = gz(b"x");
        let sent = body.clone();
        let server = serve(move |_| answer("200 OK", &[], &sent));
        let slow = Fetcher {
            every: Duration::from_secs(60),
            ..fetcher(&server, GLOBAL)
        };
        let (said, _, _tmp) = run(&slow, &download(REGISTRY, &body));
        // Only once it is all there.
        let all = Said::Received(body.len() as u64);
        assert_eq!(said, [all, Said::Unpacked(1)]);
    });
}

#[test]
fn a_redirect_anywhere_else_is_not_followed() {
    bounded(|| {
        let elsewhere = network("The download comes from an address Hive does not allow.");
        for to in [
            "https://evil.example/x",
            "http://github.com/x",
            "https://github.com:444/x",
            "https://me@github.com/x",
            "https://127.0.0.1/x",
            "https://x.github.com/x",
            "file:///etc/passwd",
        ] {
            let location = to.to_owned();
            let server = serve(move |_| answer("302 Found", &[("location", &location)], b""));
            let why = why(&fetcher(&server, GLOBAL), &download(REGISTRY, b"x"));
            assert_eq!(why, elsewhere, "{to}");
            assert_eq!(server.seen.lock().unwrap().len(), 1);
        }
    });
}

#[test]
fn at_most_five_redirects_are_followed() {
    bounded(|| {
        for (redirects, ends) in [(REDIRECTS, true), (REDIRECTS + 1, false)] {
            let body = gz(b"x");
            let sent = body.clone();
            let server = serve(move |seen| {
                let path = seen.line.split(' ').nth(1).unwrap();
                let at = path.strip_prefix("/hop").map_or(0, |n| n.parse().unwrap());
                if at == redirects {
                    return answer("200 OK", &[], &sent);
                }
                // Relative to the one before.
                let next = format!("/hop{}", at + 1);
                answer("307 Temporary Redirect", &[("location", &next)], b"")
            });
            let (said, code, _tmp) = run(&fetcher(&server, GLOBAL), &download(REGISTRY, &body));
            assert_eq!(code == 0, ends);
            let many = network("The download was redirected more than 5 times.");
            assert_eq!(said == [Said::Failed(many)], !ends);
            assert_eq!(server.seen.lock().unwrap().len(), REDIRECTS + 1);
        }
    });
}

#[test]
fn another_answer_than_a_file_fails() {
    bounded(|| {
        for (status, headers, code) in [
            ("404 Not Found", &[][..], 404),
            ("500 Oops", &[("location", "/x")][..], 500),
            // A redirect to nowhere.
            ("302 Found", &[], 302),
            ("206 Partial Content", &[], 206),
        ] {
            let server = serve(move |_| answer(status, headers, b"x"));
            let why = why(&fetcher(&server, GLOBAL), &download(REGISTRY, b"x"));
            let message = format!("registry.npmjs.org answered {code}.");
            assert_eq!(why, network(&message));
        }
    });
}

#[test]
fn a_private_address_is_never_reached() {
    bounded(|| {
        let server = serve(|_| answer("200 OK", &[], b"x"));
        let fetcher = fetcher(&server, IpAddr::V4(Ipv4Addr::new(192, 168, 0, 1)));
        let private = "Hive could not download from registry.npmjs.org: \
                       it is on a private network.";
        assert_eq!(why(&fetcher, &download(REGISTRY, b"x")), network(private));
        assert!(server.seen.lock().unwrap().is_empty());
    });
}

#[test]
fn another_file_is_refused_and_no_more_than_its_size_is_read() {
    bounded(|| {
        let body = gz(b"program");
        let mut other = body.clone();
        *other.last_mut().unwrap() ^= 1;
        let longer = vec![0; 40 << 20];
        for sent in [other, body[1..].to_vec(), longer] {
            let server = serve(move |_| answer("200 OK", &[], &sent));
            let (said, code, tmp) = run(&fetcher(&server, GLOBAL), &download(REGISTRY, &body));
            assert_eq!(code, 1);
            assert_eq!(said.last(), Some(&Said::Failed(archive::mismatch())));
            let kept = tmp.path().join(ARCHIVE).metadata().unwrap().len();
            assert!(kept <= body.len() as u64, "{kept}");
            assert!(!tmp.path().join(FILES).exists());
        }
    });
}

#[test]
fn a_server_that_goes_silent_or_takes_too_long_is_given_up_on() {
    bounded(|| {
        let late =
            network("Hive could not download from registry.npmjs.org: it did not answer in time.");
        let body = [&b"ab"[..], TRICKLE, &[b'x'; 200]].concat();
        let sent = body.clone();
        let server = serve(move |_| answer("200 OK", &[], &sent));
        let named = download(REGISTRY, &body);
        // Silent for longer than it may be, then slow for longer than all of it may take.
        let short = Duration::from_millis(100);
        let silent = Fetcher {
            stall: short,
            ..fetcher(&server, GLOBAL)
        };
        assert_eq!(why(&silent, &named), late);
        let slow = Fetcher {
            time: Duration::from_millis(700),
            ..fetcher(&server, GLOBAL)
        };
        let before = Instant::now();
        assert_eq!(why(&slow, &named), late);
        assert!(before.elapsed() >= Duration::from_millis(700));
        // One that never answers.
        let mute = serve(|_| {
            std::thread::sleep(Duration::from_secs(2));
            Vec::new()
        });
        let silent = Fetcher {
            stall: short,
            ..fetcher(&mute, GLOBAL)
        };
        assert_eq!(why(&silent, &named), late);
    });
}

#[test]
fn a_download_that_cannot_be_written_says_the_space_it_needs() {
    bounded(|| {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("archive");
        std::fs::write(&path, "").unwrap();
        // Open for reading alone: the disk takes nothing.
        let mut file = File::open(&path).unwrap();
        let (server, download) = (github(b"x".to_vec()), download(RELEASE, b"x"));
        let fetcher = fetcher(&server, GLOBAL);
        let deadline = Instant::now() + Duration::from_secs(20);
        let answer = fetcher.answer(&download.url, deadline).unwrap();
        let (mut said, last) = (Vec::new(), Instant::now());
        let progress = Progress {
            said: &mut said,
            last,
        };
        let wrote = fetcher.write(answer, &download, &mut file, (progress, deadline));
        let failed = wrote.unwrap_err();
        assert_eq!(failed.kind, Kind::Disk);
        assert!(failed.message.ends_with("MB of free space."));
        assert_eq!(std::fs::read(&path).unwrap(), b"");
    });
}

#[test]
fn a_refused_connection_says_its_cause_and_never_the_address() {
    bounded(|| {
        let server = github(Vec::new());
        // GitHub answers with a signed address, whose host then refuses the connection.
        let failed = why(&fetcher_of(&server, GLOBAL, 1), &download(RELEASE, b"x"));
        assert_eq!(server.seen.lock().unwrap().len(), 1);
        assert_eq!(failed.kind, Kind::Network);
        let start = "Hive could not download from release-assets.githubusercontent.com: ";
        assert!(failed.message.starts_with(start), "{}", failed.message);
        let cause = failed.message.to_lowercase();
        assert!(cause.contains("connection refused"), "{cause}");
        for hidden in ["https:", "sig=", "secret"] {
            assert!(!cause.contains(hidden), "{cause}");
        }
    });
}

#[test]
fn a_download_cut_or_not_read_fails() {
    bounded(|| {
        // Fewer bytes than it said.
        let server = serve(|_| b"HTTP/1.1 200 OK\r\ncontent-length: 9\r\n\r\nab".to_vec());
        let named = download(REGISTRY, b"123456789");
        let cut = why(&fetcher(&server, GLOBAL), &named);
        assert_eq!(cut.kind, Kind::Network);
        let start = "Hive could not download from registry.npmjs.org: ";
        assert!(cut.message.starts_with(start), "{}", cut.message);
        // A URL is never in what is said: it may carry a token.
        assert!(!cut.message.contains("https:"), "{}", cut.message);

        // No thread to read it.
        let mut starved = fetcher(&server, GLOBAL);
        starved.net.reader = usize::MAX / 2;
        let starved = why(&starved, &named);
        assert_eq!(starved.kind, Kind::Network);
        assert!(starved.message.starts_with(start), "{}", starved.message);
    });
}

#[test]
fn a_download_nobody_waits_for_ends() {
    bounded(|| {
        let body = gz(b"x");
        let sent = body.clone();
        let server = serve(move |_| answer("200 OK", &[], &sent));
        let tmp = tempfile::tempdir().unwrap();
        let fetcher = fetcher(&server, GLOBAL);
        let download = download(REGISTRY, &body);
        // An output that takes nothing any more, as a closed pipe.
        let mut gone: &mut [u8] = &mut [];
        assert_eq!(fetcher.run(tmp.path(), &download, &mut gone), 1);
        assert!(!tmp.path().join(FILES).exists());
    });
}

#[test]
fn a_folder_it_cannot_write_in_fails_before_anything_is_asked() {
    bounded(|| {
        let server = serve(|_| answer("200 OK", &[], b"x"));
        let fetcher = fetcher(&server, GLOBAL);
        let named = download(REGISTRY, b"x");
        let tmp = tempfile::tempdir().unwrap();
        // An archive there already is never written over.
        std::fs::write(tmp.path().join(ARCHIVE), "x").unwrap();
        for folder in [tmp.path().to_owned(), tmp.path().join("none")] {
            let mut out = Vec::new();
            assert_eq!(fetcher.run(&folder, &named, &mut out), 1);
            let said = String::from_utf8(out).unwrap();
            assert!(said.contains(r#""kind":"disk""#), "{said}");
        }
        assert!(server.seen.lock().unwrap().is_empty());
    });
}

#[test]
fn the_limits_are_the_spikes() {
    let fetcher = Fetcher::default();
    assert_eq!((fetcher.time, fetcher.stall), (TIME, STALL));
    assert_eq!((TIME.as_secs(), STALL.as_secs()), (600, 30));
    assert_eq!((fetcher.every, EVERY.as_millis()), (EVERY, 250));
}

#[test]
fn what_the_app_carries_is_checked_and_unpacked_with_nothing_asked_of_the_network() {
    let tmp = tempfile::tempdir().unwrap();
    let (body, carried) = (gz(b"#!program"), tmp.path().join("carried.tgz"));
    std::fs::write(&carried, &body).unwrap();
    let named = download(REGISTRY, &body);
    let said_of = |into: &str, archive: &Path, download: &Download| {
        let into = tmp.path().join(into);
        std::fs::create_dir(&into).unwrap();
        let mut out = Vec::new();
        let code = unpack(&into, archive, download, &mut out);
        let line: Said = serde_json::from_slice(&out).unwrap();
        (line, code, into.join(FILES))
    };
    let (said, code, files) = said_of("one", &carried, &named);
    assert_eq!((said, code), (Said::Unpacked(9), 0));
    assert_eq!(std::fs::read(files.join("server")).unwrap(), b"#!program");
    // Left as it was, in the app.
    assert_eq!(std::fs::read(&carried).unwrap(), body);

    let other = gz(b"#!another");
    let (said, code, files) = said_of("two", &carried, &download(REGISTRY, &other));
    let Said::Failed(why) = said else {
        panic!("{said:?}");
    };
    assert_eq!((why.kind, code, files.exists()), (Kind::Mismatch, 1, false));
    let expected = "Hive's own copy of it is not the file Hive's list names.";
    assert_eq!(why.message, expected);
    // Nor is more of it copied than one byte past its size.
    std::fs::write(&carried, [&body[..], &[0; 100]].concat()).unwrap();
    let (said, _, files) = said_of("long", &carried, &named);
    assert!(matches!(said, Said::Failed(why) if why.kind == Kind::Mismatch));
    let copied = std::fs::metadata(files.with_file_name(ARCHIVE)).unwrap();
    assert_eq!(copied.len(), body.len() as u64 + 1);
    // The file it names, and no archive: refused as a downloaded one is.
    std::fs::write(&carried, b"no archive").unwrap();
    let (said, _, _) = said_of("refused", &carried, &download(REGISTRY, b"no archive"));
    assert!(matches!(said, Said::Failed(why) if why.kind == Kind::Archive));
    // Nowhere to copy it to.
    let mut out = Vec::new();
    let none = tmp.path().join("nowhere");
    assert_eq!(unpack(&none, &carried, &named, &mut out), 1);
    let said: Said = serde_json::from_slice(&out).unwrap();
    assert!(matches!(said, Said::Failed(why) if why.kind == Kind::Disk));
    // Nor room for it.
    let mut full: &mut [u8] = &mut [0; 3];
    let why = fill(&mut full, &body, &named).unwrap_err();
    assert_eq!(why.kind, Kind::Disk);
    // Not there; there, but not to be read (a folder opens): neither is a full disk.
    let folder = tmp.path().join("folder");
    std::fs::create_dir(&folder).unwrap();
    for (into, carried) in [("three", tmp.path().join("none")), ("four", folder)] {
        let (said, code, files) = said_of(into, &carried, &named);
        let Said::Failed(why) = said else {
            panic!("{said:?}");
        };
        assert_eq!((why.kind, code), (Kind::Mismatch, 1));
        let start = "Hive's own copy of it cannot be read: ";
        assert!(why.message.starts_with(start), "{}", why.message);
        assert!(!files.with_file_name(ARCHIVE).exists());
    }
}

/// What `fetcher` wrote of the list, what it said, and its exit code.
fn list(fetcher: &Fetcher) -> (Vec<u8>, String, u8) {
    let (mut out, mut errors) = (Vec::new(), Vec::new());
    let code = fetcher.list(&mut out, &mut errors);
    (out, String::from_utf8(errors).unwrap(), code)
}

/// Why the list was not read: said on the log, with nothing written.
fn unlisted(fetcher: &Fetcher) -> ServerFailure {
    let (out, said, code) = list(fetcher);
    assert_eq!((out.as_slice(), code), (b"".as_slice(), 1));
    serde_json::from_str(&said).unwrap()
}

#[test]
fn the_list_is_read_from_its_one_address_as_it_is() {
    bounded(|| {
        let server = serve(|_| answer("200 OK", &[], b"signature\n\xff{}"));
        let read = list(&fetcher(&server, GLOBAL));
        assert_eq!(read, (b"signature\n\xff{}".to_vec(), String::new(), 0));
        let seen = server.seen.lock().unwrap().clone();
        let asked: Vec<_> = seen.iter().map(|s| (host_of(s), s.line.clone())).collect();
        let line = "GET /hive-ade/plugins/list/index.json HTTP/1.1".to_owned();
        assert_eq!(asked, [(LIST_HOST.to_owned(), line)]);
    });
}

#[test]
fn a_list_that_is_not_there_or_elsewhere_is_not_read() {
    bounded(|| {
        for (status, headers, said) in [
            ("404 Not Found", vec![], "404"),
            // Not even to where a server may be downloaded from.
            ("302 Found", vec![("location", RELEASE)], "302"),
        ] {
            let server = serve(move |_| answer(status, &headers, b"x"));
            let why = unlisted(&fetcher(&server, GLOBAL));
            assert_eq!(why, network(&format!("{LIST_HOST} answered {said}.")));
            assert_eq!(server.seen.lock().unwrap().len(), 1);
        }
        let server = serve(|_| answer("200 OK", &[], b"x"));
        let private = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));
        let why = unlisted(&fetcher(&server, private));
        let denied =
            format!("Hive could not download from {LIST_HOST}: it is on a private network.");
        assert_eq!(why, network(&denied));
        assert!(server.seen.lock().unwrap().is_empty());
    });
}

#[test]
fn a_list_that_is_too_large_or_too_slow_is_given_up_on() {
    bounded(|| {
        let server = serve(|_| answer("200 OK", &[], &vec![b'x'; listed::LIMIT]));
        assert_eq!(list(&fetcher(&server, GLOBAL)).0.len(), listed::LIMIT);
        let server = serve(|_| answer("200 OK", &[], &vec![b'x'; listed::LIMIT + 1]));
        let why = unlisted(&fetcher(&server, GLOBAL));
        let large = "The new list is larger than 2097152 bytes, so it was not used.";
        assert_eq!(why, failed(Kind::Mismatch, large));

        // Always something, never all of it: the time is for the whole of it.
        assert_eq!(LIST_TIME, Duration::from_secs(15));
        let slow = [&b"ab"[..], TRICKLE, &[b'x'; 200]].concat();
        let server = serve(move |_| answer("200 OK", &[], &slow));
        let short = Fetcher {
            time: Duration::from_millis(500),
            ..fetcher(&server, GLOBAL)
        };
        let late = format!("Hive could not download from {LIST_HOST}: it did not answer in time.");
        assert_eq!(unlisted(&short), network(&late));
    });
}

/// Who reads it left: before the first byte, or once it has them all and they are to be flushed.
struct Gone {
    takes: bool,
}

impl Write for Gone {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let gone = || std::io::Error::other("gone");
        self.takes.then_some(bytes.len()).ok_or_else(gone)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::Error::other("gone at the end"))
    }
}

#[test]
fn a_list_nobody_waits_for_is_a_failure() {
    bounded(|| {
        let server = serve(|_| answer("200 OK", &[], b"x"));
        for (takes, said) in [(false, "gone"), (true, "gone at the end")] {
            let mut errors = Vec::new();
            let code = fetcher(&server, GLOBAL).list(&mut Gone { takes }, &mut errors);
            assert_eq!(code, 1);
            let why: ServerFailure = serde_json::from_slice(&errors).unwrap();
            assert_eq!(
                why,
                failed(Kind::Other, format!("Nobody waits for it: {said}"))
            );
        }
    });
}

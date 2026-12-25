use std::str::FromStr;

use super::*;
use crate::https::{self, GLOBAL, HOST, Server, answer, serve};

/// Names resolve to `ips`; a connection goes to `127.0.0.1`, trusting `roots` (the test CA
/// unless told otherwise).
struct Routed {
    ips: Vec<IpAddr>,
    roots: Option<Vec<Certificate>>,
}

impl Resolve for Routed {
    fn lookup(&self, _: &str) -> std::io::Result<Vec<IpAddr>> {
        Ok(self.ips.clone())
    }

    fn route(&self, _: IpAddr) -> IpAddr {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    }

    fn roots(&self) -> Option<Vec<Certificate>> {
        self.roots.clone()
    }
}

/// A resolver that fails, or takes a second.
struct Failing(bool);

impl Resolve for Failing {
    fn lookup(&self, _: &str) -> std::io::Result<Vec<IpAddr>> {
        if self.0 {
            std::thread::sleep(Duration::from_secs(1));
        }
        Err(std::io::Error::other("no such name"))
    }
}

fn ip(text: &str) -> IpAddr {
    IpAddr::from_str(text).unwrap()
}

fn routed(ips: &[&str]) -> Net {
    let ips = ips.iter().map(|text| ip(text)).collect();
    let roots = Some(vec![https::ca()]);
    Net::new(Arc::new(Routed { ips, roots }))
}

fn grant() -> Vec<String> {
    vec![HOST.to_owned()]
}

fn get(url: &str) -> Request {
    Request {
        method: "GET".into(),
        url: url.into(),
        headers: Vec::new(),
        body: Vec::new(),
    }
}

fn url(server: &Server, path: &str) -> String {
    format!("https://{HOST}:{}{path}", server.port)
}

const LONG: Duration = Duration::from_secs(20);

#[test]
fn a_pattern_names_its_host_or_one_label_before_it() {
    let cases = [
        ("api.github.com", "api.github.com", true),
        ("api.github.com", "github.com", false),
        ("api.github.com", "x.api.github.com", false),
        ("*.sentry.io", "o1.sentry.io", true),
        ("*.sentry.io", "a.b.sentry.io", false),
        ("*.sentry.io", "sentry.io", false),
        ("*.sentry.io", ".sentry.io", false),
        ("*.sentry.io", "evilsentry.io", false),
        ("*.sentry.io", "o1.sentry.io.evil.com", false),
    ];
    for (pattern, host, expected) in cases {
        assert_eq!(matches(pattern, host), expected, "{pattern} {host}");
    }
}

#[test]
fn only_addresses_of_the_internet_are_global() {
    let global = [
        "1.1.1.1",
        "8.8.8.8",
        "9.255.255.255",
        "11.0.0.0",
        "100.63.255.255",
        "100.128.0.0",
        "126.255.255.255",
        "128.0.0.0",
        "169.253.0.1",
        "169.255.0.1",
        "172.15.255.255",
        "172.32.0.0",
        "192.0.1.1",
        "192.0.3.1",
        "192.88.98.1",
        "192.88.100.1",
        "192.167.0.1",
        "192.169.0.1",
        "193.0.0.1",
        "198.17.255.255",
        "198.20.0.0",
        "198.51.99.1",
        "198.51.101.1",
        "198.52.100.1",
        "203.0.112.1",
        "203.0.114.1",
        "203.1.113.1",
        "223.255.255.255",
        "2000::1",
        "2001:200::1",
        "2001:db9::1",
        "2606:4700::1111",
        "3ffe:ffff::1",
        "3fff:1000::1",
        "2002:808:808::1",
        "64:ff9b::808:808",
    ];
    let local = [
        "0.0.0.0",
        "0.1.2.3",
        "10.0.0.1",
        "10.255.255.255",
        "100.64.0.0",
        "100.127.255.255",
        "127.0.0.1",
        "127.255.255.254",
        "169.254.169.254",
        "172.16.0.0",
        "172.31.255.255",
        "192.0.0.8",
        "192.0.2.1",
        "192.88.99.1",
        "192.168.1.1",
        "198.18.0.1",
        "198.19.255.255",
        "198.51.100.7",
        "203.0.113.9",
        "224.0.0.1",
        "239.255.255.250",
        "240.0.0.1",
        "255.255.255.255",
        "::",
        "::1",
        "::ffff:8.8.8.8",
        "::ffff:127.0.0.1",
        "::8.8.8.8",
        "fe80::1",
        "fc00::1",
        "fd12:3456::1",
        "ff02::1",
        "fec0::1",
        "100::1",
        "1fff:ffff::1",
        "4000::1",
        "2001::1",
        "2001:1ff::1",
        "2001:db8::1",
        "3fff::1",
        "3fff:fff::1",
        "2002:7f00:1::1",
        "2002:a00:1::1",
        "64:ff9b::7f00:1",
        "64:ff9b::a9fe:a9fe",
        "64:ff9b:1::808:808",
        "64:ff9a::808:808",
        "64:ff9b:0:0:1::808:808",
    ];
    for text in global {
        assert!(is_global(ip(text)), "{text} is global");
    }
    for text in local {
        assert!(!is_global(ip(text)), "{text} is not");
    }
}

#[test]
fn only_https_to_a_granted_name_is_asked() {
    let mut net = routed(&["8.8.8.8"]);
    let denied = [
        format!("http://{HOST}/"),
        "ftp://api.plugin.test/".into(),
        "https://other.plugin.test/".into(),
        format!("https://user@{HOST}/"),
        format!("https://user:pass@{HOST}/"),
        format!("https://:pass@{HOST}/"),
        "https://127.0.0.1/".into(),
        "https://[::1]/".into(),
        "https://0x7f.1/".into(),
        "https://2130706433/".into(),
    ];
    let mut network = grant();
    network.extend(["127.0.0.1", "0x7f.1", "2130706433"].map(String::from));
    for url in denied {
        let refused = net.request(&network, &get(&url), LONG);
        assert_eq!(refused, Err(Refusal::Denied), "{url}");
    }
    // Nothing granted: nothing reached.
    let refused = net.request(&[], &get(&format!("https://{HOST}/")), LONG);
    assert_eq!(refused, Err(Refusal::Denied));
    let not_url = net.request(&grant(), &get("https//nothing"), LONG);
    assert!(matches!(not_url, Err(Refusal::Failed(why)) if why.starts_with("not a URL")));
    // A URL of exactly the most bytes is read; one byte more is not.
    let at = |len: usize| {
        let head = format!("https://{HOST}/");
        format!("{head}{}", "a".repeat(len - head.len()))
    };
    let long = net.request(&grant(), &get(&at(URL_LIMIT + 1)), LONG);
    let why = format!("the URL is longer than {URL_LIMIT} bytes");
    assert_eq!(long, Err(Refusal::Failed(why)));
    let private = routed(&["127.0.0.1"]).request(&grant(), &get(&at(URL_LIMIT)), LONG);
    assert_eq!(private, Err(Refusal::Denied));
}

#[test]
fn a_request_out_of_its_limits_is_refused() {
    let mut net = routed(&["127.0.0.1"]);
    let url = format!("https://{HOST}/");
    let with = |change: &dyn Fn(&mut Request)| {
        let mut request = get(&url);
        change(&mut request);
        request
    };
    let header = |name: &str, value: &str| (name.to_owned(), value.to_owned());
    let failed = |why: &str| Err(Refusal::Failed(why.to_owned()));
    let cases: [(Request, Result<Response, Refusal>); 9] = [
        (
            with(&|r| r.method = "TRACE".into()),
            failed(r#""TRACE" is not a method Hive sends"#),
        ),
        (
            with(&|r| r.method = "get".into()),
            failed(r#""get" is not a method Hive sends"#),
        ),
        (
            with(&|r| r.body = vec![0; REQUEST_LIMIT + 1]),
            failed("the body is larger than 1048576 bytes"),
        ),
        (
            with(&|r| r.headers = vec![header("x", "y"); HEADERS + 1]),
            failed("more than 64 headers"),
        ),
        (
            with(&|r| r.headers = vec![header(&"x".repeat(HEADER_NAME + 1), "y")]),
            failed("a header longer than 256 bytes or with a value longer than 8192"),
        ),
        (
            with(&|r| r.headers = vec![header("x", &"y".repeat(HEADER_VALUE + 1))]),
            failed("a header longer than 256 bytes or with a value longer than 8192"),
        ),
        (
            with(&|r| r.headers = vec![header("Host", "elsewhere")]),
            failed(r#"the header "Host" is Hive's to set"#),
        ),
        (
            with(&|r| r.headers = vec![header("transfer-encoding", "chunked")]),
            failed(r#"the header "transfer-encoding" is Hive's to set"#),
        ),
        (
            with(&|r| r.headers = vec![header("Proxy-Anything", "x")]),
            failed(r#"the header "Proxy-Anything" is Hive's to set"#),
        ),
    ];
    for (request, expected) in cases {
        assert_eq!(net.request(&grant(), &request, LONG), expected);
    }
    // At each limit it goes on (to the lookup, which finds this machine).
    let at_limits = [
        with(&|r| r.body = vec![0; REQUEST_LIMIT]),
        with(&|r| r.headers = vec![header("x", "y"); HEADERS]),
        with(&|r| r.headers = vec![header(&"x".repeat(HEADER_NAME), &"y".repeat(HEADER_VALUE))]),
    ];
    for request in at_limits {
        assert_eq!(net.request(&grant(), &request, LONG), Err(Refusal::Denied));
    }
    // Nothing left of the call: not asked.
    let late = net.request(&grant(), &get(&url), Duration::ZERO);
    assert_eq!(late, Err(Refusal::Timeout));
}

#[test]
fn at_most_ten_requests_go_out_in_a_second() {
    let mut net = routed(&["127.0.0.1"]);
    let start = Instant::now();
    let later = start + Duration::from_millis(500);
    assert_eq!(net.count(start), Ok(()));
    for _ in 1..RATE {
        assert_eq!(net.count(later), Ok(()));
    }
    let past = Err(Refusal::Failed("more than 10 requests in a second".into()));
    assert_eq!(net.count(start + Duration::from_millis(999)), past);
    // A second after the first, there is room for one more, and only one.
    assert_eq!(net.count(start + Duration::from_secs(1)), Ok(()));
    assert_eq!(net.count(start + Duration::from_secs(1)), past);
    // Through `request` too: the eleventh within the second is refused before its lookup.
    let mut net = routed(&["127.0.0.1"]);
    let url = format!("https://{HOST}/");
    for _ in 0..RATE {
        assert_eq!(
            net.request(&grant(), &get(&url), LONG),
            Err(Refusal::Denied)
        );
    }
    let why = "more than 10 requests in a second".to_owned();
    assert_eq!(
        net.request(&grant(), &get(&url), LONG),
        Err(Refusal::Failed(why))
    );
}

#[test]
fn a_name_with_any_private_address_is_refused() {
    let url = format!("https://{HOST}/");
    // `127.0.0.1.nip.io` and its kind: a public name for this machine.
    for ips in [
        &["127.0.0.1"][..],
        &["8.8.8.8", "10.0.0.1"],
        &["2606:4700::1", "::1"],
        &["169.254.169.254"],
        &["64:ff9b::a00:1"],
    ] {
        let refused = routed(ips).request(&grant(), &get(&url), LONG);
        assert_eq!(refused, Err(Refusal::Denied), "{ips:?}");
    }
    let none = routed(&[]).request(&grant(), &get(&url), LONG);
    let why = format!("{HOST} has no address");
    assert_eq!(none, Err(Refusal::Failed(why)));
    let mut failing = Net::new(Arc::new(Failing(false)));
    let failed = failing.request(&grant(), &get(&url), LONG);
    let why = format!("{HOST}: no such name");
    assert_eq!(failed, Err(Refusal::Failed(why)));
    // A lookup that outlasts what is left of the call.
    let mut slow = Net::new(Arc::new(Failing(true)));
    let late = slow.request(&grant(), &get(&url), Duration::from_millis(100));
    assert_eq!(late, Err(Refusal::Timeout));
}

#[test]
fn the_systems_resolver_reaches_what_it_resolves() {
    let found = System.lookup("localhost").unwrap();
    assert!(found.iter().all(|ip| ip.is_loopback()), "{found:?}");
    assert!(!found.is_empty());
    assert_eq!(System.route(GLOBAL), GLOBAL);
    assert!(System.roots().is_none());
    // `localhost` is this machine: refused, whatever was granted.
    let mut net = Net::default();
    let refused = net.request(&["localhost".into()], &get("https://localhost/"), LONG);
    assert_eq!(refused, Err(Refusal::Denied));
}

#[test]
fn a_granted_host_is_reached_at_the_checked_address() {
    let server = serve(|seen| {
        let body = format!("{} {}", seen.line, String::from_utf8_lossy(&seen.body));
        answer(
            "200 OK",
            &[("x-answer", "yes"), ("x-text", "café")],
            body.as_bytes(),
        )
    });
    let mut net = routed(&[&GLOBAL.to_string()]);
    let request = Request {
        method: "POST".into(),
        url: url(&server, "/v1/things?q=1"),
        headers: vec![("Authorization".into(), "Bearer t".into())],
        body: b"hello".to_vec(),
    };
    let response = net.request(&grant(), &request, LONG).unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(response.body, b"POST /v1/things?q=1 HTTP/1.1 hello");
    let header = |name: &str| {
        let found = response.headers.iter().find(|(n, _)| n == name);
        found.map(|(_, value)| value.clone())
    };
    assert_eq!(header("x-answer").as_deref(), Some("yes"));
    assert_eq!(header("x-text").as_deref(), Some("café"));
    let seen = server.seen.lock().unwrap()[0].clone();
    let sent = |name: &str| seen.headers.iter().any(|(n, _)| n == name);
    assert!(
        seen.headers
            .contains(&("authorization".into(), "Bearer t".into()))
    );
    // No cookie, and the client's own name.
    assert!(!sent("cookie"));
    let agent = seen
        .headers
        .iter()
        .find(|(n, _)| n == "user-agent")
        .unwrap();
    assert!(agent.1.starts_with("Hive-plugins/"), "{agent:?}");
}

#[test]
fn a_request_goes_out_over_a_post_quantum_key_exchange() {
    let server = serve(|_| answer("200 OK", &[], b""));
    let mut net = routed(&[&GLOBAL.to_string()]);
    let response = net.request(&grant(), &get(&url(&server, "/")), LONG);
    assert_eq!(response.map(|r| r.status), Ok(200));
    // The provider the process installed offers it first, and the connection agreed on it.
    let installed = rustls::crypto::CryptoProvider::get_default().unwrap();
    let first = installed.kx_groups.first().map(|group| group.name());
    assert_eq!(first, Some(rustls::NamedGroup::X25519MLKEM768));
    let seen = server.seen.lock().unwrap()[0].clone();
    assert_eq!(seen.group, Some(rustls::NamedGroup::X25519MLKEM768));
}

#[test]
fn a_redirect_is_never_followed() {
    let server = serve(|seen| match seen.line.starts_with("GET /next") {
        true => answer("200 OK", &[], b"followed"),
        false => answer("302 Found", &[("location", "/next")], b""),
    });
    let mut net = routed(&[&GLOBAL.to_string()]);
    let response = net
        .request(&grant(), &get(&url(&server, "/")), LONG)
        .unwrap();
    assert_eq!(response.status, 302);
    let location = response.headers.iter().find(|(n, _)| n == "location");
    assert_eq!(location.map(|(_, v)| v.as_str()), Some("/next"));
    assert_eq!(server.seen.lock().unwrap().len(), 1);
}

#[test]
fn a_response_past_its_limits_fails() {
    let most = RESPONSE_LIMIT as usize;
    let server = serve(move |seen| {
        let size = if seen.line.contains("/big") {
            most + 1
        } else {
            most
        };
        let mut headers: Vec<(String, String)> = Vec::new();
        for n in 0..HEADERS + 10 {
            headers.push((format!("x-{n}"), "v".into()));
        }
        let headers: Vec<(&str, &str)> = (headers.iter())
            .map(|(n, v)| (n.as_str(), v.as_str()))
            .collect();
        answer("200 OK", &headers, &vec![b'x'; size])
    });
    let mut net = routed(&[&GLOBAL.to_string()]);
    let whole = net
        .request(&grant(), &get(&url(&server, "/most")), LONG)
        .unwrap();
    assert_eq!(whole.body.len(), most);
    assert_eq!(whole.headers.len(), HEADERS);
    let big = net.request(&grant(), &get(&url(&server, "/big")), LONG);
    let why = format!("the response is larger than {RESPONSE_LIMIT} bytes");
    assert_eq!(big, Err(Refusal::Failed(why)));
}

#[test]
fn a_server_that_does_not_answer_in_time_times_out() {
    let server = serve(|seen| {
        // The head at once, then the connection closed.
        if seen.line.contains("/cut") {
            return b"HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\nab".to_vec();
        }
        // The head at once, the body after the time is up.
        if seen.line.contains("/body") {
            let mut head = b"HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\nab".to_vec();
            head.extend_from_slice(https::TRICKLE);
            head.extend_from_slice(b"cdefghij");
            return head;
        }
        std::thread::sleep(Duration::from_secs(2));
        answer("200 OK", &[], b"late")
    });
    let mut net = routed(&[&GLOBAL.to_string()]);
    let short = Duration::from_millis(500);
    let late = net.request(&grant(), &get(&url(&server, "/")), short);
    assert_eq!(late, Err(Refusal::Timeout));
    let late = net.request(&grant(), &get(&url(&server, "/body")), short);
    assert_eq!(late, Err(Refusal::Timeout));
    let cut = net.request(&grant(), &get(&url(&server, "/cut")), short);
    assert!(matches!(cut, Err(Refusal::Failed(_))), "{cut:?}");
}

/// [`Routed`], each lookup taking `delay`.
struct Slow {
    routed: Routed,
    delay: Duration,
}

impl Resolve for Slow {
    fn lookup(&self, host: &str) -> std::io::Result<Vec<IpAddr>> {
        std::thread::sleep(self.delay);
        self.routed.lookup(host)
    }

    fn route(&self, ip: IpAddr) -> IpAddr {
        self.routed.route(ip)
    }

    fn roots(&self) -> Option<Vec<Certificate>> {
        self.routed.roots()
    }
}

#[test]
fn the_lookup_the_connection_and_every_byte_share_one_deadline() {
    let server = serve(|seen| {
        // Its whole body one byte every 300 ms: each read is quick, all of them are not.
        let mut trickled = b"HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\n".to_vec();
        if seen.line.contains("/two") {
            trickled = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n".to_vec();
        }
        trickled.extend_from_slice(https::TRICKLE);
        trickled.extend_from_slice(b"0123456789");
        trickled
    });
    let mut net = routed(&[&GLOBAL.to_string()]);
    let started = Instant::now();
    let trickled = net.request(
        &grant(),
        &get(&url(&server, "/ten")),
        Duration::from_secs(1),
    );
    assert_eq!(trickled, Err(Refusal::Timeout));
    let took = started.elapsed();
    assert!(took < Duration::from_millis(1800), "{took:?}");
    // A trickle that ends in time is read whole.
    let two = net
        .request(&grant(), &get(&url(&server, "/two")), LONG)
        .unwrap();
    assert_eq!(two.body, b"01");
    // The lookup's time is the request's: what it took is not given again.
    let slow = Slow {
        routed: Routed {
            ips: vec![GLOBAL],
            roots: Some(vec![https::ca()]),
        },
        delay: Duration::from_millis(700),
    };
    let mut net = Net::new(Arc::new(slow));
    let started = Instant::now();
    let late = net.request(
        &grant(),
        &get(&url(&server, "/ten")),
        Duration::from_secs(1),
    );
    assert_eq!(late, Err(Refusal::Timeout));
    assert!(started.elapsed() < Duration::from_millis(1800));
}

#[test]
fn a_thread_the_system_will_not_start_fails() {
    // A stack no system gives.
    let refused = spawn(1 << 60, || {});
    assert!(
        matches!(&refused, Err(Refusal::Failed(why)) if why.starts_with("no thread: ")),
        "{refused:?}"
    );
    assert_eq!(spawn(STACK, || {}), Ok(()));
    assert_eq!(STACK, 262_144);
    // The answer's reader, likewise: the request fails, saying why.
    let server = serve(|_| answer("200 OK", &[], b"x"));
    let mut net = routed(&[&GLOBAL.to_string()]);
    net.reader = 1 << 60;
    let refused = net.request(&grant(), &get(&url(&server, "/")), LONG);
    assert!(
        matches!(&refused, Err(Refusal::Failed(why)) if why.starts_with("no thread: ")),
        "{refused:?}"
    );
}

#[test]
fn what_cannot_be_reached_or_trusted_fails() {
    // No server there.
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let free = port.local_addr().unwrap().port();
    drop(port);
    let mut net = routed(&[&GLOBAL.to_string()]);
    let refused = net.request(&grant(), &get(&format!("https://{HOST}:{free}/")), LONG);
    assert!(matches!(refused, Err(Refusal::Failed(_))), "{refused:?}");
    // The system's trust: the test CA is not in it.
    let server = serve(|_| answer("200 OK", &[], b"x"));
    let ips = vec![GLOBAL];
    let mut untrusted = Net::new(Arc::new(Routed { ips, roots: None }));
    let refused = untrusted.request(&grant(), &get(&url(&server, "/")), LONG);
    assert!(matches!(refused, Err(Refusal::Failed(_))), "{refused:?}");
    // A header the client cannot send.
    let mut bad = get(&url(&server, "/"));
    bad.headers = vec![("bad name".into(), "v".into())];
    let refused = net.request(&grant(), &bad, LONG);
    assert!(matches!(refused, Err(Refusal::Failed(_))), "{refused:?}");
}

#[test]
fn an_error_is_said_with_its_causes() {
    let inner = std::io::Error::other("the cause");
    let outer = std::io::Error::other(inner);
    assert_eq!(said(&outer), "the cause");
    #[derive(Debug)]
    struct Chain(std::io::Error);
    impl std::fmt::Display for Chain {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("outer")
        }
    }
    impl std::error::Error for Chain {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.0)
        }
    }
    let chain = Chain(std::io::Error::other("inner\nline"));
    assert_eq!(said(&chain), "outer: inner line");
}

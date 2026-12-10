use std::sync::Arc;
use std::time::Duration;

use hive_protocol::plugin::host::Answer;
use serde_json::json;

use super::*;
use crate::https::{self, GLOBAL, HOST, answer, serve};
use crate::net::{Net, Resolve};
use crate::runtime::{Host as Service, Shared};

/// A service that answers each host call with the next of `answers` and keeps what it was
/// asked.
struct Scripted {
    asked: Vec<(String, Json)>,
    answers: Vec<Result<Answer, String>>,
}

impl Service for Scripted {
    fn call(&mut self, call: &str, args: Json) -> Result<Answer, String> {
        self.asked.push((call.to_owned(), args));
        self.answers.remove(0)
    }
}

/// A guest whose service answers `answers`, in turn.
fn guest(answers: Vec<Result<Answer, String>>) -> (Guest, Arc<Mutex<Scripted>>) {
    let service = Arc::new(Mutex::new(Scripted {
        asked: Vec::new(),
        answers,
    }));
    let shared: Shared = service.clone();
    let net = Arc::new(Mutex::new(Net::default()));
    (Guest::new(shared, net), service)
}

fn value(value: Json) -> Result<Answer, String> {
    Ok(Answer::Value(value))
}

fn error(text: &str) -> Result<Answer, String> {
    Ok(Answer::Error(text.into()))
}

#[test]
fn each_call_asks_the_service_and_reads_its_answer() {
    let (mut guest, service) = guest(vec![
        value(json!([{"name": "a", "folder": true}, {"name": "b.rs", "folder": false}])),
        value(json!("text")),
        value(json!({"status": 0, "stdout": "out", "stderr": "err"})),
        value(json!({"status": null, "stdout": "", "stderr": ""})),
        value(json!([{"id": "s1", "state": "working", "title": "Fix", "activity": "Edit"}])),
        value(json!(null)),
        value(json!(true)),
        value(json!(2.5)),
        value(json!("dark")),
        value(json!(null)),
        value(json!("kept")),
        value(json!(null)),
        value(json!(null)),
        value(json!(null)),
        value(json!(null)),
    ]);
    let entries = guest.list_dir("/w".into(), "src".into()).unwrap().unwrap();
    let named: Vec<_> = entries
        .iter()
        .map(|e| (e.name.as_str(), e.folder))
        .collect();
    assert_eq!(named, [("a", true), ("b.rs", false)]);
    let text = guest.read_file("/w".into(), "a.rs".into()).unwrap();
    assert_eq!(text, Ok("text".to_owned()));
    let ran = guest.run("docker".into(), vec!["ps".into()], "/w".into());
    let ran = ran.unwrap().unwrap();
    assert_eq!(
        (ran.status, ran.stdout, ran.stderr),
        (Some(0), "out".into(), "err".into())
    );
    let killed = guest
        .run("docker".into(), Vec::new(), "/w".into())
        .unwrap()
        .unwrap();
    assert_eq!(killed.status, None);
    let agents = guest.list_agents().unwrap().unwrap();
    let agent = &agents[0];
    let shown = (&*agent.id, &*agent.state, &*agent.title, &*agent.activity);
    assert_eq!(shown, ("s1", "working", "Fix", "Edit"));
    assert_eq!(guest.notify("T".into(), "B".into()).unwrap(), Ok(()));
    let settings: Vec<_> = (0..4)
        .map(|_| guest.get_setting("k".into()).unwrap().unwrap())
        .collect();
    let read = |setting: &Option<Setting>| match setting {
        Some(Setting::Boolean(on)) => json!(on),
        Some(Setting::Number(n)) => json!(n),
        Some(Setting::Text(text)) => json!(text),
        None => json!(null),
    };
    let read: Vec<_> = settings.iter().map(read).collect();
    assert_eq!(read, [json!(true), json!(2.5), json!("dark"), json!(null)]);
    assert_eq!(
        guest.storage_get("k".into()).unwrap(),
        Ok(Some("kept".into()))
    );
    assert_eq!(guest.storage_get("k".into()).unwrap(), Ok(None));
    assert_eq!(
        guest.storage_set("k".into(), Some("v".into())).unwrap(),
        Ok(())
    );
    assert_eq!(guest.storage_set("k".into(), None).unwrap(), Ok(()));
    assert_eq!(guest.refresh_view("count".into()).unwrap(), Ok(()));
    let asked = service.lock().unwrap().asked.clone();
    let expected = [
        ("list-dir", json!({"worktree": "/w", "path": "src"})),
        ("read-file", json!({"worktree": "/w", "path": "a.rs"})),
        (
            "run",
            json!({"program": "docker", "args": ["ps"], "cwd": "/w"}),
        ),
        ("run", json!({"program": "docker", "args": [], "cwd": "/w"})),
        ("list-agents", json!({})),
        ("notify", json!({"title": "T", "body": "B"})),
        ("get-setting", json!({"key": "k"})),
        ("get-setting", json!({"key": "k"})),
        ("get-setting", json!({"key": "k"})),
        ("get-setting", json!({"key": "k"})),
        ("storage-get", json!({"key": "k"})),
        ("storage-get", json!({"key": "k"})),
        ("storage-set", json!({"key": "k", "value": "v"})),
        ("storage-set", json!({"key": "k", "value": null})),
        ("refresh-view", json!({"id": "count"})),
    ]
    .map(|(call, args)| (call.to_owned(), args));
    assert_eq!(asked, expected);
}

#[test]
fn a_refusal_is_the_errors_case_and_a_strange_answer_fails() {
    let (mut guest, _) = guest(vec![
        error("denied"),
        error("unsupported"),
        error("timeout"),
        error("no such\n file"),
        Ok(Answer::Trap("x".into())),
        Ok(Answer::Timeout("2s".into())),
        value(json!(7)),
        value(json!([{"name": "a"}])),
        value(json!({"status": 1.5, "stdout": "", "stderr": ""})),
        value(json!({"status": 4_294_967_296_u64, "stdout": "", "stderr": ""})),
        value(json!([{"id": "s1"}])),
        value(json!({"x": 1})),
        value(json!(1)),
        value(json!("x")),
    ]);
    let read = |guest: &mut Guest| guest.read_file("/w".into(), "a".into()).unwrap();
    assert_eq!(read(&mut guest), Err(Error::Denied));
    assert_eq!(read(&mut guest), Err(Error::Unsupported));
    assert_eq!(read(&mut guest), Err(Error::Timeout));
    assert_eq!(read(&mut guest), Err(Error::Failed("no such file".into())));
    assert_eq!(read(&mut guest), Err(Error::Failed("x".into())));
    assert_eq!(read(&mut guest), Err(Error::Failed("2s".into())));
    fn strange<T>(what: &str) -> Result<T, Error> {
        Err(Error::Failed(format!("the service answered {what}")))
    }
    assert_eq!(read(&mut guest), strange("7"));
    let listed = guest.list_dir("/w".into(), String::new()).unwrap();
    assert_eq!(listed, strange(r#"[{"name":"a"}]"#));
    let ran = |guest: &mut Guest| guest.run("p".into(), Vec::new(), "/w".into()).unwrap();
    let fraction = r#"{"status":1.5,"stderr":"","stdout":""}"#;
    assert_eq!(ran(&mut guest), strange(fraction));
    let wide = r#"{"status":4294967296,"stderr":"","stdout":""}"#;
    assert_eq!(ran(&mut guest), strange(wide));
    assert_eq!(guest.list_agents().unwrap(), strange(r#"[{"id":"s1"}]"#));
    assert_eq!(
        guest.get_setting("k".into()).unwrap(),
        strange(r#"{"x":1}"#)
    );
    assert_eq!(
        guest.notify("t".into(), String::new()).unwrap(),
        strange("1")
    );
    assert_eq!(
        guest.storage_set("k".into(), None).unwrap(),
        strange(r#""x""#)
    );
}

#[test]
fn a_call_too_large_to_send_is_refused_here() {
    let (mut guest, service) = guest(vec![value(json!(null))]);
    // Its JSON: the key, the quotes and the rest, past the limit by one byte.
    let key = "k".repeat(ARGS_LIMIT);
    let refused = guest.storage_get(key).unwrap();
    let why = format!("its arguments are larger than {ARGS_LIMIT} bytes");
    assert_eq!(refused, Err(Error::Failed(why)));
    assert!(service.lock().unwrap().asked.is_empty());
    // A log too large is dropped, the plugin none the wiser.
    let message = "m".repeat(ARGS_LIMIT);
    assert!(guest.log(Level::Info, message).is_ok());
    assert!(service.lock().unwrap().asked.is_empty());
    // At the limit it goes: `{"key":"…"}` is 10 bytes more than the key.
    let key = "k".repeat(ARGS_LIMIT - 10);
    assert_eq!(guest.storage_get(key).unwrap(), Ok(None));
}

#[test]
fn a_service_that_cannot_be_asked_traps_the_guest() {
    let (mut guest, _) = guest(vec![Err("the frames broke".into())]);
    let trapped = guest.read_file("/w".into(), "a".into());
    assert!(
        trapped
            .unwrap_err()
            .to_string()
            .contains("the frames broke")
    );
}

/// Resolves to a global address, reaching the local server.
struct Routed;

impl Resolve for Routed {
    fn lookup(&self, _: &str) -> std::io::Result<Vec<std::net::IpAddr>> {
        Ok(vec![GLOBAL])
    }

    fn route(&self, _: std::net::IpAddr) -> std::net::IpAddr {
        std::net::Ipv4Addr::LOCALHOST.into()
    }

    fn roots(&self) -> Option<Vec<reqwest::Certificate>> {
        Some(vec![https::ca()])
    }
}

#[test]
fn a_request_is_made_here_within_the_calls_grant_and_time() {
    let server = serve(|seen| answer("201 Created", &[("x-a", "b")], &seen.body));
    let (mut guest, service) = guest(Vec::new());
    guest.net = Arc::new(Mutex::new(Net::new(Arc::new(Routed))));
    guest.deadline = std::time::Instant::now() + Duration::from_secs(20);
    let request = || Request {
        method: "PUT".into(),
        url: format!("https://{HOST}:{}/", server.port),
        headers: Vec::new(),
        body: b"sent".to_vec(),
    };
    // Not granted for this call: denied, nothing sent.
    assert_eq!(guest.https_request(request()).unwrap(), Err(Error::Denied));
    guest.network = vec![HOST.into()];
    let response = guest.https_request(request()).unwrap().unwrap();
    assert_eq!((response.status, &response.body[..]), (201, &b"sent"[..]));
    assert!(response.headers.contains(&("x-a".into(), "b".into())));
    let mut bad = request();
    bad.method = "BREW".into();
    let refused = guest.https_request(bad).unwrap();
    let why = r#""BREW" is not a method Hive sends"#.to_owned();
    assert_eq!(refused, Err(Error::Failed(why)));
    // Nothing left of the call.
    guest.deadline = std::time::Instant::now();
    assert_eq!(guest.https_request(request()).unwrap(), Err(Error::Timeout));
    // The service never saw any of it.
    assert!(service.lock().unwrap().asked.is_empty());
}

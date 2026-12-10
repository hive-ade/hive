use super::*;
use crate::host;

fn output(stdout: &str) -> Output {
    Output {
        status: Some(0),
        stdout: stdout.to_owned(),
        stderr: String::new(),
    }
}

fn request(method: &str, url: &str) -> Request {
    Request {
        method: method.to_owned(),
        url: url.to_owned(),
        headers: vec![("accept".into(), "application/json".into())],
        body: Vec::new(),
    }
}

fn agent(id: &str) -> Agent {
    Agent {
        id: id.to_owned(),
        state: "working".to_owned(),
        title: "Fix it".to_owned(),
        activity: "Editing".to_owned(),
    }
}

#[test]
fn every_call_is_answered_from_its_fixture_and_recorded() {
    let host = FakeHost::install();
    let entries = vec![DirEntry {
        name: "src".into(),
        folder: true,
    }];
    let response = Response {
        status: 200,
        headers: Vec::new(),
        body: b"{}".to_vec(),
    };
    host.dir("/w", "", Ok(entries.clone()))
        .file("/w", "a.txt", Ok("text".into()))
        .response("GET", "https://api.github.com/x", Ok(response.clone()))
        .program("docker", &["ps", "-a"], Ok(output("web")))
        .agents(Ok(vec![agent("a1")]))
        .setting("mode", Some(Setting::Text("fast".into())));

    host::log(Level::Warn, "careful");
    assert_eq!(host::list_dir("/w", ""), Ok(entries));
    assert_eq!(host::read_file("/w", "a.txt"), Ok("text".into()));
    let get = request("GET", "https://api.github.com/x");
    assert_eq!(host::https_request(&get), Ok(response));
    assert_eq!(host::run("docker", &["ps", "-a"], "/w"), Ok(output("web")));
    assert_eq!(host::list_agents(), Ok(vec![agent("a1")]));
    assert_eq!(host::notify("Done", "It built"), Ok(()));
    let mode = host::get_setting("mode");
    assert_eq!(mode, Ok(Some(Setting::Text("fast".into()))));
    assert_eq!(host::refresh_view("containers"), Ok(()));

    let expected = vec![
        Call::Log {
            level: Level::Warn,
            message: "careful".into(),
        },
        Call::ListDir {
            worktree: "/w".into(),
            path: String::new(),
        },
        Call::ReadFile {
            worktree: "/w".into(),
            path: "a.txt".into(),
        },
        Call::HttpsRequest(get),
        Call::Run {
            program: "docker".into(),
            args: vec!["ps".into(), "-a".into()],
            cwd: "/w".into(),
        },
        Call::ListAgents,
        Call::Notify {
            title: "Done".into(),
            body: "It built".into(),
        },
        Call::GetSetting { key: "mode".into() },
        Call::RefreshView {
            id: "containers".into(),
        },
    ];
    assert_eq!(host.calls(), expected);
}

#[test]
fn a_fixture_may_be_a_failure() {
    let host = FakeHost::install();
    host.dir("/w", "x", Err(Error::Failed("not a folder".into())))
        .file("/w", "big", Err(Error::Timeout))
        .response("POST", "https://a.io/", Err(Error::Timeout))
        .program("docker", &[], Err(Error::Unsupported))
        .agents(Err(Error::Timeout))
        .setting("token", None);
    let failed = Err(Error::Failed("not a folder".into()));
    assert_eq!(host::list_dir("/w", "x"), failed);
    assert_eq!(host::read_file("/w", "big"), Err(Error::Timeout));
    let post = request("POST", "https://a.io/");
    assert_eq!(host::https_request(&post), Err(Error::Timeout));
    assert_eq!(host::run("docker", &[], "/w"), Err(Error::Unsupported));
    assert_eq!(host::list_agents(), Err(Error::Timeout));
    assert_eq!(host::get_setting("token"), Ok(None));
}

/// What a call without a fixture answers.
fn none<T>(call: &str) -> Result<T, Error> {
    Err(Error::Failed(format!(
        "the fake host has no answer for {call}"
    )))
}

#[test]
fn a_call_without_a_fixture_fails_naming_it() {
    let host = FakeHost::install();
    host.program("docker", &["ps"], Ok(output("")))
        .file("/w", "a", Ok(String::new()))
        .dir("/w", "a", Ok(Vec::new()))
        .response(
            "GET",
            "https://a.io/",
            Ok(Response {
                status: 204,
                headers: Vec::new(),
                body: Vec::new(),
            }),
        );
    // Another program's arguments, path, folder or method are not the fixture's.
    let run = r#"Run { program: "docker", args: ["ps", "-a"], cwd: "/w" }"#;
    assert_eq!(host::run("docker", &["ps", "-a"], "/w"), none(run));
    let read = r#"ReadFile { worktree: "/w", path: "b" }"#;
    assert_eq!(host::read_file("/w", "b"), none(read));
    let list = r#"ListDir { worktree: "/v", path: "a" }"#;
    assert_eq!(host::list_dir("/v", "a"), none(list));
    let head = request("HEAD", "https://a.io/");
    let asked = format!("{:?}", Call::HttpsRequest(head.clone()));
    assert_eq!(host::https_request(&head), none(&asked));
    assert_eq!(host::list_agents(), none("ListAgents"));
    let setting = r#"GetSetting { key: "mode" }"#;
    assert_eq!(host::get_setting("mode"), none(setting));
}

#[test]
fn a_denied_permission_refuses_its_calls_only() {
    let host = FakeHost::install();
    host.dir("/w", "", Ok(Vec::new()))
        .file("/w", "a", Ok(String::new()))
        .program("docker", &[], Ok(output("")))
        .agents(Ok(Vec::new()))
        .response("GET", "https://a.io/", Err(Error::Timeout));
    for permission in [
        Permission::Files,
        Permission::Network,
        Permission::Process,
        Permission::Agents,
        Permission::Notify,
    ] {
        host.deny(permission);
    }
    assert_eq!(host::list_dir("/w", ""), Err(Error::Denied));
    assert_eq!(host::read_file("/w", "a"), Err(Error::Denied));
    let get = request("GET", "https://a.io/");
    assert_eq!(host::https_request(&get), Err(Error::Denied));
    assert_eq!(host::run("docker", &[], "/w"), Err(Error::Denied));
    assert_eq!(host::list_agents(), Err(Error::Denied));
    assert_eq!(host::notify("t", "b"), Err(Error::Denied));
    // What needs no permission still works, and every call is recorded.
    assert_eq!(host::refresh_view("v"), Ok(()));
    assert_eq!(host::storage_get("k"), Ok(None));
    assert_eq!(host.calls().len(), 8);
}

#[test]
fn each_call_needs_its_permission() {
    let at = || ("/w".to_owned(), String::new());
    let needs = [
        (
            Call::ListDir {
                worktree: at().0,
                path: at().1,
            },
            Some(Permission::Files),
        ),
        (
            Call::ReadFile {
                worktree: at().0,
                path: at().1,
            },
            Some(Permission::Files),
        ),
        (
            Call::HttpsRequest(request("GET", "https://a.io/")),
            Some(Permission::Network),
        ),
        (
            Call::Run {
                program: "docker".into(),
                args: Vec::new(),
                cwd: at().0,
            },
            Some(Permission::Process),
        ),
        (Call::ListAgents, Some(Permission::Agents)),
        (
            Call::Notify {
                title: "t".into(),
                body: "b".into(),
            },
            Some(Permission::Notify),
        ),
        (
            Call::Log {
                level: Level::Info,
                message: "m".into(),
            },
            None,
        ),
        (Call::GetSetting { key: "k".into() }, None),
        (Call::StorageGet { key: "k".into() }, None),
        (
            Call::StorageSet {
                key: "k".into(),
                value: None,
            },
            None,
        ),
        (Call::RefreshView { id: "v".into() }, None),
    ];
    for (call, permission) in needs {
        assert_eq!(call.permission(), permission, "{call:?}");
    }
}

#[test]
fn the_store_keeps_values_in_memory() {
    let host = FakeHost::install();
    host.stored("seen", "3");
    assert_eq!(host::storage_get("seen"), Ok(Some("3".into())));
    assert_eq!(host::storage_set("last", Some("web")), Ok(()));
    assert_eq!(host::storage_set("seen", None), Ok(()));
    assert_eq!(host::storage_get("seen"), Ok(None));
    let kept = BTreeMap::from([("last".to_owned(), "web".to_owned())]);
    assert_eq!(host.storage(), kept);
    let set = Call::StorageSet {
        key: "last".into(),
        value: Some("web".into()),
    };
    assert_eq!(host.calls()[1], set);
}

#[test]
fn without_a_fake_host_every_call_is_unsupported() {
    host::log(Level::Error, "nobody hears it");
    assert_eq!(host::list_dir("/w", ""), Err(Error::Unsupported));
    assert_eq!(host::read_file("/w", "a"), Err(Error::Unsupported));
    let get = request("GET", "https://a.io/");
    assert_eq!(host::https_request(&get), Err(Error::Unsupported));
    assert_eq!(host::run("docker", &[], "/w"), Err(Error::Unsupported));
    assert_eq!(host::list_agents(), Err(Error::Unsupported));
    assert_eq!(host::notify("t", "b"), Err(Error::Unsupported));
    assert_eq!(host::get_setting("k"), Err(Error::Unsupported));
    assert_eq!(host::storage_get("k"), Err(Error::Unsupported));
    assert_eq!(host::storage_set("k", None), Err(Error::Unsupported));
    assert_eq!(host::refresh_view("v"), Err(Error::Unsupported));
}

#[test]
fn a_fake_host_is_the_threads_until_it_is_dropped() {
    let first = FakeHost::install();
    host::log(Level::Info, "one");
    let second = FakeHost::install();
    host::log(Level::Info, "two");
    // The first one going leaves the second in place.
    drop(first);
    host::log(Level::Info, "three");
    let said = |message: &str| Call::Log {
        level: Level::Info,
        message: message.into(),
    };
    assert_eq!(second.calls(), [said("two"), said("three")]);
    drop(second);
    assert_eq!(host::refresh_view("v"), Err(Error::Unsupported));
    // Another thread has a host of its own.
    let here = FakeHost::install();
    let there = std::thread::spawn(|| host::refresh_view("v"))
        .join()
        .unwrap();
    assert_eq!(there, Err(Error::Unsupported));
    assert!(here.calls().is_empty());
}

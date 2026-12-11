use hive_plugin::testing::{Call, FakeHost, Permission};
use hive_plugin::view::Node;

use super::*;

fn at(worktree: &str) -> Context {
    Context {
        host: None,
        worktree: Some(worktree.to_owned()),
    }
}

const NOWHERE: Context = Context {
    host: None,
    worktree: None,
};

fn output(status: Option<i32>, stdout: &str, stderr: &str) -> Output {
    let (stdout, stderr) = (stdout.to_owned(), stderr.to_owned());
    Output {
        status,
        stdout,
        stderr,
    }
}

/// A fake host where `docker compose ps` answers `answer`.
fn listing(answer: Result<Output, Error>) -> FakeHost {
    let host = FakeHost::install();
    host.program("docker", &PS, answer);
    host
}

/// A fake host where `docker compose ps` prints `stdout` and succeeds.
fn printing(stdout: &str) -> FakeHost {
    listing(Ok(output(Some(0), stdout, "")))
}

/// Compose 2.21 and later: an object a line, with fields this plugin does not read.
const LINES: &str = r#"{"ID":"1a","Name":"shop-web-1","Image":"nginx","Project":"shop","Service":"web","State":"running","Status":"Up 2 hours","Health":"","ExitCode":0,"Publishers":[{"URL":"0.0.0.0","TargetPort":80}]}
{"Name":"shop-db-1","Service":"db","State":"running","Status":"Up 2 hours (unhealthy)","Health":"unhealthy","ExitCode":0}

{"Name":"shop-worker-1","Service":"worker","State":"exited","Status":"Exited (1) 3 minutes ago","ExitCode":1}
"#;

/// Before Compose 2.21: one array.
const ARRAY: &str = r#"[{"Name":"shop-web-1","Service":"web","State":"running","Status":"Up 2 hours","Health":null},
 {"Name":"shop-cache-1","Service":"cache","State":"exited","Status":"Exited (0) 1 minute ago","ExitCode":0}]"#;

fn rows(view: View) -> Vec<Row> {
    match &view.nodes[..] {
        [Node::List(rows)] => rows.clone(),
        nodes => panic!("not one list: {nodes:?}"),
    }
}

fn container(service: &str) -> Row {
    Row::new(service)
        .icon("box")
        .action(format!("restart:{service}"), "Restart")
}

#[test]
fn the_panel_lists_the_containers_printed_a_line_each() {
    let _host = printing(LINES);
    let view = Docker.render_view("containers", &at("/w")).unwrap();
    let web = Row::new("web")
        .icon("box")
        .state("state.working")
        .detail("Up 2 hours")
        .action("restart:web", "Restart");
    let db = Row::new("db")
        .icon("box")
        .state("state.error")
        .detail("Up 2 hours (unhealthy)")
        .action("restart:db", "Restart");
    let worker = Row::new("worker")
        .icon("box")
        .state("state.error")
        .detail("Exited (1) 3 minutes ago")
        .action("restart:worker", "Restart");
    assert_eq!(rows(view), [web, db, worker]);
}

#[test]
fn the_panel_lists_the_containers_printed_as_an_array() {
    let _host = printing(ARRAY);
    let view = Docker.render_view("containers", &at("/w")).unwrap();
    let labels: Vec<_> = rows(view).into_iter().map(|row| row.label).collect();
    assert_eq!(labels, ["web", "cache"]);
}

#[test]
fn each_state_has_its_colour() {
    let cases = [
        (r#"{"State":"running"}"#, "state.working"),
        (r#"{"State":"running","Health":"healthy"}"#, "state.working"),
        (r#"{"State":"running","Health":"unhealthy"}"#, "state.error"),
        (r#"{"State":"dead"}"#, "state.error"),
        (r#"{"State":"exited","ExitCode":137}"#, "state.error"),
        (r#"{"State":"exited","ExitCode":0}"#, "state.ended"),
        (r#"{"State":"exited"}"#, "state.ended"),
        (r#"{"State":"restarting"}"#, "state.permission"),
        (r#"{"State":"paused"}"#, "state.permission"),
        (r#"{"State":"created"}"#, "state.idle"),
        (r#"{}"#, "state.idle"),
    ];
    for (line, colour) in cases {
        let container: Container = serde_json::from_str(line).unwrap();
        assert_eq!(container.colour(), colour, "{line}");
    }
}

#[test]
fn a_service_compose_could_not_have_named_gets_no_restart() {
    let long = "a".repeat(128);
    let longer = "a".repeat(129);
    let printed = [
        format!(r#"{{"Service":"{long}","Status":""}}"#),
        format!(r#"{{"Service":"{longer}"}}"#),
        r#"{"Service":"-d"}"#.to_owned(),
        r#"{"Service":"web; rm -rf /"}"#.to_owned(),
        r#"{"Service":"Web_2.x-1"}"#.to_owned(),
        r#"{"Name":"lonely"}"#.to_owned(),
        r#"{}"#.to_owned(),
    ];
    let _host = printing(&printed.join("\n"));
    let view = Docker.render_view("containers", &at("/w")).unwrap();
    let plain = |label: &str| Row::new(label).icon("box").state("state.idle");
    let expected = [
        container(&long).state("state.idle"),
        plain(&longer),
        plain("-d"),
        plain("web; rm -rf /"),
        container("Web_2.x-1").state("state.idle"),
        plain("lonely"),
        plain("Unnamed container"),
    ];
    assert_eq!(rows(view), expected);
    assert!(named("a") && named("0db") && !named(""));
}

#[test]
fn the_panel_and_the_status_say_why_there_is_nothing() {
    let empty = |view: View| match &view.nodes[..] {
        [Node::Empty(message)] => message.clone(),
        nodes => panic!("not one empty node: {nodes:?}"),
    };
    let _host = printing("  \n");
    let view = Docker.render_view("containers", &at("/w")).unwrap();
    assert_eq!(empty(view), "No containers: docker compose up starts them");
    let status = Docker.render_status("running", &at("/w")).unwrap();
    let expected = Status::new("0 running")
        .icon("box")
        .tooltip("Compose containers running: 0 of 0")
        .command("restart");
    assert_eq!(status, expected);
    let view = Docker.render_view("containers", &NOWHERE).unwrap();
    assert_eq!(empty(view), "No worktree in view");
    let status = Docker.render_status("running", &NOWHERE).unwrap();
    let alone = Status::new("")
        .icon("box")
        .tooltip("Docker: no worktree in view")
        .command("restart");
    assert_eq!(status, alone);

    // Not a Compose project: docker's own words.
    let stderr = "\nno configuration file provided: not found\n";
    let _host = listing(Ok(output(Some(1), "", stderr)));
    let view = Docker.render_view("containers", &at("/w")).unwrap();
    assert_eq!(empty(view), "No Compose project in this worktree");
    let status = Docker.render_status("running", &at("/w")).unwrap();
    let alone = Status::new("")
        .icon("box")
        .tooltip("No Compose project in this worktree")
        .command("restart");
    assert_eq!(status, alone);
}

/// The panel's message and the status item's tooltip when docker answers `answer`.
fn said(answer: Result<Output, Error>) -> (String, Status) {
    let _host = listing(answer);
    let view = Docker.render_view("containers", &at("/w")).unwrap();
    let status = Docker.render_status("running", &at("/w")).unwrap();
    match &view.nodes[..] {
        [Node::Empty(message)] => (message.clone(), status),
        nodes => panic!("not one empty node: {nodes:?}"),
    }
}

#[test]
fn a_failure_is_shown_never_a_crash() {
    let failed = |status, stderr: &str| said(Ok(output(status, "", stderr))).0;
    let why = "Cannot connect to the Docker daemon at unix:///var/run/docker.sock";
    let said_first = failed(Some(1), &format!("  {why}\nmore\n"));
    assert_eq!(said_first, format!("docker compose ps failed: {why}"));
    assert_eq!(
        failed(Some(3), " \n"),
        "docker compose ps failed (exit status 3)"
    );
    assert_eq!(
        failed(None, ""),
        "docker compose ps failed (ended by a signal)"
    );
    // Its error clipped: 200 characters at most.
    let fits = "x".repeat(200);
    assert_eq!(
        failed(Some(1), &fits),
        format!("docker compose ps failed: {fits}")
    );
    let clipped = format!("docker compose ps failed: {}…", "x".repeat(199));
    assert_eq!(failed(Some(1), &"x".repeat(201)), clipped);
    // Not run at all.
    let gone = "docker is not on the login PATH";
    let (message, status) = said(Err(Error::Failed(gone.into())));
    assert_eq!(message, format!("Docker could not run: {gone}"));
    let expected = Status::new("")
        .icon("box")
        .tooltip(format!("Docker could not run: {gone}"))
        .state("state.error")
        .command("restart");
    assert_eq!(status, expected);
    let (message, _) = said(Err(Error::Timeout));
    assert_eq!(message, "Docker could not run: timed out");
}

#[test]
fn output_it_cannot_read_is_shown_never_a_crash() {
    let unread = "docker compose ps printed what this plugin cannot read";
    for printed in [
        "not json",
        "{\"Service\":\"web\"}\n{\"Service\":",
        "[{\"Service\":\"web\"}",
        "{\"Service\":42}",
        "{\"ExitCode\":\"one\"}",
        "[1, 2]",
        "\"text\"",
    ] {
        let (message, status) = said(Ok(output(Some(0), printed, "")));
        assert_eq!(message, unread, "{printed}");
        assert_eq!(status.state.as_deref(), Some("state.error"));
    }
}

#[test]
fn without_process_granted_it_says_why() {
    let host = printing(LINES);
    host.deny(Permission::Process);
    let message = "Docker could not run: not granted";
    let view = Docker.render_view("containers", &at("/w")).unwrap();
    assert_eq!(view.nodes, [Node::Empty(message.into())]);
    let status = Docker.render_status("running", &at("/w")).unwrap();
    assert_eq!(status.tooltip.as_deref(), Some(message));
    assert!(
        Docker
            .on_action("containers", "restart:web", &at("/w"))
            .is_err()
    );
}

#[test]
fn the_status_item_counts_the_running_containers() {
    let _host = printing(LINES);
    let status = Docker.render_status("running", &at("/w")).unwrap();
    let expected = Status::new("2 running")
        .icon("box")
        .tooltip("Compose containers running: 2 of 3")
        .state("state.error")
        .command("restart");
    assert_eq!(status, expected);
    // Nothing failing: no colour.
    let _host = printing(ARRAY);
    let status = Docker.render_status("running", &at("/w")).unwrap();
    assert_eq!(status.text, "1 running");
    assert_eq!(status.state, None);
}

const RESTART_WEB: [&str; 3] = ["compose", "restart", "web"];

fn run(args: &[&str]) -> Call {
    Call::Run {
        program: "docker".into(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        cwd: "/w".into(),
    }
}

#[test]
fn restart_restarts_a_listed_service_in_the_worktree() {
    let host = printing(LINES);
    host.program("docker", &RESTART_WEB, Ok(output(Some(0), "", "")));
    Docker
        .on_action("containers", "restart:web", &at("/w"))
        .unwrap();
    let refresh = Call::RefreshView {
        id: "running".into(),
    };
    assert_eq!(host.calls(), [run(&PS), run(&RESTART_WEB), refresh]);
}

#[test]
fn restart_takes_only_a_service_listed_now() {
    let host = printing(LINES);
    let failed = |action: &str, context: &Context| {
        Docker.on_action("containers", action, context).unwrap_err()
    };
    assert_eq!(
        failed("restart:api", &at("/w")),
        "no service api in this worktree"
    );
    assert_eq!(
        failed("restart:", &at("/w")),
        "no service  in this worktree"
    );
    assert_eq!(failed("restart:web", &NOWHERE), "no worktree in view");
    assert_eq!(failed("stop:web", &at("/w")), "no action stop:web");
    let long = format!("restart:{}", "y".repeat(300));
    let said = failed(&long, &at("/w"));
    assert!(said.ends_with("y… in this worktree"), "{said}");
    assert_eq!(
        said.chars().count(),
        "no service ".len() + 200 + " in this worktree".len()
    );
    // Only the listing ran: nothing restarted.
    assert!(host.calls().iter().all(|call| *call == run(&PS)));

    // A listed service Compose could not have named is never passed on.
    let host = printing(r#"{"Service":"-d"}"#);
    assert_eq!(
        failed("restart:-d", &at("/w")),
        "no service -d in this worktree"
    );
    assert_eq!(host.calls(), [run(&PS)]);
}

#[test]
fn a_restart_that_fails_says_why() {
    let host = printing(LINES);
    let refused = "service \"web\" is not running";
    host.program("docker", &RESTART_WEB, Ok(output(Some(1), "", refused)));
    let said = Docker
        .on_action("containers", "restart:web", &at("/w"))
        .unwrap_err();
    assert_eq!(said, format!("docker compose restart failed: {refused}"));
    // The listing failing first: its why.
    let _host = listing(Ok(output(Some(1), "", "no configuration file provided")));
    let said = Docker
        .on_action("containers", "restart:web", &at("/w"))
        .unwrap_err();
    assert_eq!(said, "No Compose project in this worktree");
}

#[test]
fn the_timer_renders_both_again() {
    let host = FakeHost::install();
    Docker.on_event(&Event::Timer, &at("/w")).unwrap();
    let refresh = |id: &str| Call::RefreshView { id: id.into() };
    assert_eq!(host.calls(), [refresh("containers"), refresh("running")]);
    drop(host);
    // Without a host (natively), a refresh is not supported: the plugin says so.
    let said = Docker.on_event(&Event::Timer, &at("/w")).unwrap_err();
    assert_eq!(said, "not supported here");
    assert!(Docker.run_command("restart", &at("/w")).is_err());
}

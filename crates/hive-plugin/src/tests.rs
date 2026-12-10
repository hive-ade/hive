use super::*;
use crate::view::{Item, Row, ViewItem};

/// A plugin that contributes nothing of its own.
struct Nothing;

impl Plugin for Nothing {}

/// A plugin that says what it was called with.
#[derive(Default)]
struct Echo {
    calls: Vec<String>,
}

impl Plugin for Echo {
    fn run_command(&mut self, id: &str, context: &Context) -> Result<(), String> {
        self.calls
            .push(format!("command {id} {:?}", context.worktree));
        Ok(())
    }

    fn render_view(&mut self, id: &str, _: &Context) -> Result<View, String> {
        Ok(View::new().with(view::list([Row::new(id)])))
    }

    fn render_status(&mut self, id: &str, context: &Context) -> Result<Status, String> {
        let host = context.host.clone().unwrap_or_default();
        Ok(Status::new(format!("{id} on {host}")))
    }

    fn on_action(&mut self, view: &str, action: &str, _: &Context) -> Result<(), String> {
        Err(format!("{view} {action}"))
    }

    fn on_event(&mut self, event: &Event, _: &Context) -> Result<(), String> {
        self.calls.push(format!("event {event:?}"));
        Ok(())
    }
}

fn context() -> Context {
    Context {
        host: Some("box".into()),
        worktree: Some("/w".into()),
    }
}

#[test]
fn what_a_plugin_does_not_write_says_so() {
    let at = context();
    assert_eq!(Nothing.run_command("go", &at), Err("no command go".into()));
    assert_eq!(Nothing.render_view("list", &at), Err("no view list".into()));
    let status = Nothing.render_status("count", &at);
    assert_eq!(status, Err("no status item count".into()));
    let action = Nothing.on_action("list", "stop", &at);
    assert_eq!(action, Err("no action stop in the view list".into()));
    let event = Nothing.on_event(&Event::Timer, &at);
    assert_eq!(event, Err("no events handled".into()));
}

#[test]
fn the_exports_reach_the_plugin_with_their_arguments() {
    let mut echo = Echo::default();
    assert_eq!(
        __private::run_command(&mut echo, "go".into(), context()),
        Ok(())
    );
    let items = __private::render_view(&mut echo, "list".into(), context());
    let expected = vec![
        ViewItem {
            parent: None,
            node: Item::List,
        },
        ViewItem {
            parent: Some(0),
            node: Item::Row(Row::new("list")),
        },
    ];
    assert_eq!(items, Ok(expected));
    let status = __private::render_status(&mut echo, "count".into(), context());
    assert_eq!(status, Ok(Status::new("count on box")));
    let action = __private::on_action(&mut echo, "list".into(), "stop".into(), context());
    assert_eq!(action, Err("list stop".into()));
    let saved = Event::FileSaved("a.rs".into());
    assert_eq!(__private::on_event(&mut echo, saved, context()), Ok(()));
    let calls = [
        r#"command go Some("/w")"#,
        r#"event Event::FileSaved("a.rs")"#,
    ];
    assert_eq!(echo.calls, calls);
    // A plugin's error is passed on as it is.
    let failed = __private::render_view(&mut Nothing, "list".into(), context());
    assert_eq!(failed, Err("no view list".into()));
}

#[test]
fn a_host_calls_error_reads_as_words() {
    assert_eq!(String::from(Error::Denied), "not granted");
    assert_eq!(String::from(Error::Unsupported), "not supported here");
    assert_eq!(String::from(Error::Timeout), "timed out");
    assert_eq!(
        String::from(Error::Failed("no such file".into())),
        "no such file"
    );
}

/// `docs/plugins.md` shows the worked example (`plugins/example-todos`) as it is: its manifest,
/// and its code with its tests.
#[test]
fn the_docs_show_the_example_as_it_is() {
    let docs = include_str!("../../../docs/plugins.md");
    let manifest = include_str!("../../../plugins/example-todos/hive-plugin.json");
    let code = include_str!("../../../plugins/example-todos/src/lib.rs");
    for (file, text) in [("hive-plugin.json", manifest), ("src/lib.rs", code)] {
        let shown = format!("\n{text}```");
        assert!(
            docs.contains(&shown),
            "docs/plugins.md: copy plugins/example-todos/{file} into it"
        );
    }
}

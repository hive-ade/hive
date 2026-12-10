//! TODOs: a panel listing the files at the root of the worktree in view that mention TODO, a
//! status item with how many, a "Refresh" command and button, and both shown again when a file
//! is saved. The worked example of `docs/plugins.md`.

use hive_plugin::host::{self, Level};
use hive_plugin::view::{self, Button, Row, View};
use hive_plugin::{Context, Event, Plugin, Status};

#[derive(Default)]
struct Todos;

/// Each file at the root of `worktree` that mentions TODO, with how many lines do.
fn todos(worktree: &str) -> Result<Vec<(String, usize)>, String> {
    let entries = host::list_dir(worktree, "")?;
    let mut found = Vec::new();
    for entry in entries.iter().filter(|entry| !entry.folder) {
        // A file that is not text, or larger than 1 MiB, is not read.
        let Ok(text) = host::read_file(worktree, &entry.name) else {
            continue;
        };
        let lines = text.lines().filter(|line| line.contains("TODO")).count();
        if lines > 0 {
            found.push((entry.name.clone(), lines));
        }
    }
    Ok(found)
}

/// The view and the status item rendered again, wherever they are shown.
fn refresh() -> Result<(), String> {
    host::refresh_view("todos")?;
    Ok(host::refresh_view("count")?)
}

impl Plugin for Todos {
    fn run_command(&mut self, id: &str, _context: &Context) -> Result<(), String> {
        match id {
            "refresh" => refresh(),
            _ => Err(format!("no command {id}")),
        }
    }

    fn render_view(&mut self, _id: &str, context: &Context) -> Result<View, String> {
        let Some(worktree) = &context.worktree else {
            return Ok(View::new().with(view::empty("No worktree in view")));
        };
        let files = todos(worktree)?;
        if files.is_empty() {
            return Ok(View::new().with(view::empty("No TODOs")));
        }
        let rows = (files.into_iter())
            .map(|(file, lines)| Row::new(file).icon("file").badge(lines.to_string()));
        Ok(View::new()
            .with(view::list(rows))
            .with(Button::new("Refresh", "refresh")))
    }

    fn render_status(&mut self, _id: &str, context: &Context) -> Result<Status, String> {
        let lines: usize = match &context.worktree {
            Some(worktree) => todos(worktree)?.iter().map(|(_, lines)| lines).sum(),
            None => 0,
        };
        Ok(Status::new(format!("{lines} TODOs"))
            .icon("list")
            .tooltip("Lines that mention TODO in the worktree's root files")
            .command("refresh"))
    }

    fn on_action(&mut self, _view: &str, action: &str, _context: &Context) -> Result<(), String> {
        match action {
            // Hive renders the view again after any action: the status item is asked for.
            "refresh" => Ok(host::refresh_view("count")?),
            _ => Err(format!("no action {action}")),
        }
    }

    fn on_event(&mut self, event: &Event, _context: &Context) -> Result<(), String> {
        if let Event::FileSaved(path) = event {
            host::log(Level::Debug, &format!("{path} saved"));
        }
        refresh()
    }
}

hive_plugin::export!(Todos);

#[cfg(test)]
mod tests {
    use hive_plugin::Error;
    use hive_plugin::host::DirEntry;
    use hive_plugin::testing::{Call, FakeHost, Permission};
    use hive_plugin::view::Node;

    use super::*;

    fn at(worktree: &str) -> Context {
        Context {
            host: None,
            worktree: Some(worktree.to_owned()),
        }
    }

    fn entry(name: &str, folder: bool) -> DirEntry {
        let name = name.to_owned();
        DirEntry { name, folder }
    }

    /// A worktree `/w` holding `notes.md` (two TODOs), `main.rs` (none), a large file and a
    /// folder.
    fn worktree() -> FakeHost {
        let host = FakeHost::install();
        let entries = vec![
            entry("big.bin", false),
            entry("main.rs", false),
            entry("notes.md", false),
            entry("src", true),
        ];
        host.dir("/w", "", Ok(entries))
            .file(
                "/w",
                "big.bin",
                Err(Error::Failed("larger than 1 MiB".into())),
            )
            .file("/w", "main.rs", Ok("fn main() {}\n".into()))
            .file("/w", "notes.md", Ok("TODO: one\ndone\nTODO: two\n".into()));
        host
    }

    #[test]
    fn the_panel_lists_the_files_that_mention_todo() {
        let _host = worktree();
        let view = Todos.render_view("todos", &at("/w")).unwrap();
        let row = Row::new("notes.md").icon("file").badge("2");
        let expected = View::new()
            .with(view::list([row]))
            .with(Button::new("Refresh", "refresh"));
        assert_eq!(view, expected);
    }

    #[test]
    fn the_panel_says_when_there_is_nothing() {
        let host = FakeHost::install();
        host.dir("/w", "", Ok(vec![entry("main.rs", false)])).file(
            "/w",
            "main.rs",
            Ok("fn main() {}\n".into()),
        );
        let view = Todos.render_view("todos", &at("/w")).unwrap();
        assert_eq!(view.nodes, [Node::Empty("No TODOs".into())]);
        let none = Context {
            host: None,
            worktree: None,
        };
        let view = Todos.render_view("todos", &none).unwrap();
        assert_eq!(view.nodes, [Node::Empty("No worktree in view".into())]);
        assert_eq!(Todos.render_status("count", &none).unwrap().text, "0 TODOs");
    }

    #[test]
    fn the_status_item_counts_the_lines() {
        let _host = worktree();
        let status = Todos.render_status("count", &at("/w")).unwrap();
        assert_eq!(status.text, "2 TODOs");
        assert_eq!(status.command.as_deref(), Some("refresh"));
    }

    #[test]
    fn without_files_granted_it_says_why() {
        let host = worktree();
        host.deny(Permission::Files);
        let denied = Todos.render_view("todos", &at("/w")).unwrap_err();
        assert_eq!(denied, "not granted");
        assert!(Todos.render_status("count", &at("/w")).is_err());
    }

    #[test]
    fn refresh_and_a_saved_file_render_both_again() {
        let host = FakeHost::install();
        Todos.run_command("refresh", &at("/w")).unwrap();
        Todos
            .on_event(&Event::FileSaved("notes.md".into()), &at("/w"))
            .unwrap();
        Todos.on_event(&Event::WorktreeShown, &at("/w")).unwrap();
        Todos.on_action("todos", "refresh", &at("/w")).unwrap();
        let refresh = |id: &str| Call::RefreshView { id: id.into() };
        let log = Call::Log {
            level: Level::Debug,
            message: "notes.md saved".into(),
        };
        let both = [refresh("todos"), refresh("count")];
        let calls = [&both[..], &[log], &both, &both, &[refresh("count")]].concat();
        assert_eq!(host.calls(), calls);
        assert!(Todos.run_command("other", &at("/w")).is_err());
        assert!(Todos.on_action("todos", "other", &at("/w")).is_err());
    }
}

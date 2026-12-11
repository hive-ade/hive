//! Docker: a panel listing the Compose containers of the worktree in view (`docker compose ps`,
//! run in the worktree), each with a Restart button, a status item with how many are running,
//! and both rendered again on the manifest's `timer`. "Docker: Restart container…" only opens the
//! panel (a command with `view`). The second example of `docs/plugins.md`: a plugin that runs a
//! program, whose output it takes as untrusted.

use hive_plugin::host::{self, Output};
use hive_plugin::view::{self, Row, View};
use hive_plugin::{Context, Error, Event, Plugin, Status};
use serde::Deserialize;

/// What lists the worktree's containers, stopped ones too.
const PS: [&str; 5] = ["compose", "ps", "--all", "--format", "json"];
/// What an action's id starts with: the service follows it.
const RESTART: &str = "restart:";
/// The most characters of docker's error shown.
const CLIP: usize = 200;
/// The label Compose gives a container: the folder of its project.
const WORKING_DIR: &str = "com.docker.compose.project.working_dir";
/// The exit codes of a container stopped on purpose (`docker compose stop` sends SIGTERM, then
/// SIGKILL; Ctrl-C SIGINT): 128 and the signal.
const STOPPED: [i64; 3] = [130, 137, 143];

#[derive(Default)]
struct Docker;

/// A container as `docker compose ps --format json` prints it: the fields shown, each may be
/// missing or `null`; any other field is ignored.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Container {
    name: Option<String>,
    service: Option<String>,
    state: Option<String>,
    status: Option<String>,
    health: Option<String>,
    exit_code: Option<i64>,
    /// Docker's `key=value,…`.
    labels: Option<String>,
}

impl Container {
    /// Whether it is of the Compose project whose folder is `worktree` (as [`normal`] writes
    /// it): Compose looks for its file in the folders above too, so a worktree without one of
    /// its own would otherwise list the project of a folder above it (the main checkout's).
    fn of(&self, worktree: &str) -> bool {
        let folder = self.labels.as_deref().and_then(|l| label(l, WORKING_DIR));
        folder.is_some_and(|folder| normal(&folder) == worktree)
    }

    fn service(&self) -> &str {
        self.service.as_deref().unwrap_or_default()
    }

    fn running(&self) -> bool {
        self.state.as_deref() == Some("running")
    }

    /// Its state colour of the theme.
    fn colour(&self) -> &'static str {
        let unhealthy = self.health.as_deref() == Some("unhealthy");
        match self.state.as_deref().unwrap_or_default() {
            _ if unhealthy => "state.error",
            "dead" => "state.error",
            "exited" if !self.stopped() => "state.error",
            "running" => "state.working",
            "exited" => "state.ended",
            "restarting" | "paused" => "state.permission",
            _ => "state.idle",
        }
    }

    /// Whether it exited fine, or was stopped on purpose.
    fn stopped(&self) -> bool {
        let code = self.exit_code.unwrap_or_default();
        code == 0 || STOPPED.contains(&code)
    }

    /// Its row: the service (the container's name when the service is not one container of
    /// it), its status, and Restart when the service is one Compose could have named.
    fn row(&self, scaled: bool) -> Row {
        let service = self.service();
        let label = match self.name.as_deref() {
            Some(name) if scaled || service.is_empty() => name,
            _ if service.is_empty() => "Unnamed container",
            _ => service,
        };
        let row = Row::new(label).icon("box").state(self.colour());
        let row = match self.status.as_deref() {
            Some(status) if !status.is_empty() => row.detail(status),
            _ => row,
        };
        match named(service) {
            true => row.action(format!("{RESTART}{service}"), "Restart"),
            false => row,
        }
    }
}

/// Whether `service` is a name Compose gives a service (`[a-zA-Z0-9._-]+`), not starting with
/// `-` and at most 128 bytes here: only such a name is ever passed to `docker compose restart`,
/// after `--`, so docker never reads it as an option.
fn named(service: &str) -> bool {
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-');
    !service.is_empty()
        && service.len() <= 128
        && !service.starts_with('-')
        && service.chars().all(allowed)
}

/// The value of `key` in docker's `labels` (`key=value,…`). A value may hold commas: it runs
/// to the next `,` that starts another `key=` (a key of letters, digits, `.`, `_`, `-`, `/`).
fn label(labels: &str, key: &str) -> Option<String> {
    let is_key = |k: &str| {
        let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/');
        !k.is_empty() && k.chars().all(allowed)
    };
    let mut found: Option<String> = None;
    for part in labels.split(',') {
        match (part.split_once('='), found.as_mut()) {
            (Some((k, _)), Some(_)) if is_key(k) => break,
            (Some((k, value)), None) if k == key => found = Some(value.to_owned()),
            (_, Some(value)) => {
                value.push(',');
                value.push_str(part);
            }
            (_, None) => {}
        }
    }
    found
}

/// `path` written one way: its `.` and empty parts left out and each `..` taking the part
/// before it away, without looking at the disk.
fn normal(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    format!("/{}", parts.join("/"))
}

/// The containers `stdout` lists: a JSON array (Compose before 2.21) or an object a line
/// (since); none when it is neither.
fn parse(stdout: &str) -> Option<Vec<Container>> {
    let text = stdout.trim();
    if text.starts_with('[') {
        return serde_json::from_str(text).ok();
    }
    let lines = text.lines().filter(|line| !line.trim().is_empty());
    lines.map(|line| serde_json::from_str(line).ok()).collect()
}

/// Why the containers could not be listed.
#[derive(Debug, PartialEq)]
enum Problem {
    /// The worktree has no Compose file.
    NoProject,
    /// Anything else, as the panel says it.
    Failed(String),
}

impl Problem {
    fn message(self) -> String {
        match self {
            Problem::NoProject => "No Compose project in this worktree".to_owned(),
            Problem::Failed(why) => why,
        }
    }
}

/// `docker` with `args`, in `worktree`; why it could not run or failed.
fn docker(worktree: &str, args: &[&str]) -> Result<Output, Problem> {
    let output = host::run("docker", args, worktree).map_err(|error: Error| {
        Problem::Failed(format!("Docker could not run: {}", String::from(error)))
    })?;
    if output.status == Some(0) {
        return Ok(output);
    }
    let what = args.get(1).copied().unwrap_or_default();
    let lines: Vec<&str> = (output.stderr.lines().map(str::trim))
        .filter(|line| !line.is_empty())
        .collect();
    if lines
        .iter()
        .any(|l| l.contains("no configuration file provided"))
    {
        return Err(Problem::NoProject);
    }
    // Compose warns first (an obsolete attribute, a variable not set): the error follows.
    let warning = |line: &&&str| line.starts_with("WARN[") || line.contains("level=warning");
    let line = lines.iter().find(|line| !warning(line)).or(lines.last());
    Err(match line {
        Some(line) => Problem::Failed(format!("docker compose {what} failed: {}", clip(line))),
        None => {
            let end = match output.status {
                Some(code) => format!("exit status {code}"),
                None => "ended by a signal".to_owned(),
            };
            Problem::Failed(format!("docker compose {what} failed ({end})"))
        }
    })
}

/// `line`, at most [`CLIP`] characters, ending in `…` when cut.
fn clip(line: &str) -> String {
    match line.chars().nth(CLIP) {
        Some(_) => line.chars().take(CLIP - 1).chain(['…']).collect(),
        None => line.to_owned(),
    }
}

/// The containers of `worktree`'s own Compose project; listed, but all another project's (one
/// of a folder above it), it has none.
fn containers(worktree: &str) -> Result<Vec<Container>, Problem> {
    let output = docker(worktree, &PS)?;
    let read = "docker compose ps printed what this plugin cannot read";
    let listed = parse(&output.stdout).ok_or_else(|| Problem::Failed(read.to_owned()))?;
    let here = normal(worktree);
    let any = !listed.is_empty();
    let own: Vec<Container> = listed.into_iter().filter(|c| c.of(&here)).collect();
    match any && own.is_empty() {
        true => Err(Problem::NoProject),
        false => Ok(own),
    }
}

/// Restarts the service `service` of `worktree`, one the containers listed now have.
fn restart(worktree: &str, service: &str) -> Result<(), String> {
    let listed = containers(worktree).map_err(Problem::message)?;
    let Some(found) = listed
        .iter()
        .find(|c| c.service() == service && named(service))
    else {
        return Err(format!("no service {} in this worktree", clip(service)));
    };
    let args = ["compose", "restart", "--", found.service()];
    docker(worktree, &args).map_err(Problem::message)?;
    // Hive renders the panel again after an action: the status item is asked for.
    Ok(host::refresh_view("running")?)
}

impl Plugin for Docker {
    fn render_view(&mut self, _id: &str, context: &Context) -> Result<View, String> {
        let Some(worktree) = &context.worktree else {
            return Ok(View::new().with(view::empty("No worktree in view")));
        };
        let listed = match containers(worktree) {
            Ok(listed) => listed,
            Err(problem) => return Ok(View::new().with(view::empty(problem.message()))),
        };
        if listed.is_empty() {
            return Ok(
                View::new().with(view::empty("No containers: docker compose up starts them"))
            );
        }
        // A service of more than one container: each row says which.
        let scaled =
            |c: &Container| listed.iter().filter(|o| o.service() == c.service()).count() > 1;
        let rows = listed.iter().map(|c| c.row(scaled(c)));
        Ok(View::new().with(view::list(rows)))
    }

    fn render_status(&mut self, _id: &str, context: &Context) -> Result<Status, String> {
        // The icon alone, its tooltip saying why; a click opens the panel.
        let alone = |why: String| Status::new("").icon("box").tooltip(why).command("restart");
        let Some(worktree) = &context.worktree else {
            return Ok(alone("Docker: no worktree in view".to_owned()));
        };
        let listed = match containers(worktree) {
            Ok(listed) => listed,
            Err(Problem::NoProject) => return Ok(alone(Problem::NoProject.message())),
            Err(problem) => return Ok(alone(problem.message()).state("state.error")),
        };
        let running = listed.iter().filter(|c| c.running()).count();
        let status = Status::new(format!("{running} running"))
            .icon("box")
            .tooltip(format!(
                "Compose containers running: {running} of {}",
                listed.len()
            ))
            .command("restart");
        match listed.iter().any(|c| c.colour() == "state.error") {
            true => Ok(status.state("state.error")),
            false => Ok(status),
        }
    }

    fn on_action(&mut self, _view: &str, action: &str, context: &Context) -> Result<(), String> {
        let Some(service) = action.strip_prefix(RESTART) else {
            return Err(format!("no action {}", clip(action)));
        };
        let Some(worktree) = &context.worktree else {
            return Err("no worktree in view".to_owned());
        };
        restart(worktree, service)
    }

    fn on_event(&mut self, _event: &Event, _context: &Context) -> Result<(), String> {
        // The timer: whatever changed in Docker since, shown.
        host::refresh_view("containers")?;
        Ok(host::refresh_view("running")?)
    }
}

hive_plugin::export!(Docker);

#[cfg(test)]
mod tests;

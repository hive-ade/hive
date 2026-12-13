//! Running a workflow by hand from the Actions view (27.6, D27.3): the project's workflows
//! that take `workflow_dispatch`, read from a worktree's `HEAD` (its files are untrusted YAML,
//! read with size limits), and `gh workflow run` on the branch and inputs the user gave, as the
//! project's space account ([`crate::github::run`]). The new run is then looked for, so the
//! view can follow it as 9.32 does; the waits between the looks sleep off the runtime's
//! workers (R32.2.20).

use std::path::Path;
use std::time::Duration;

use hive_protocol::{Control, Workflow, WorkflowInput, WorkflowValue};
use serde_json::Value as Json;
use serde_norway::Value;

use crate::adapter::clip;
use crate::gh::Gh;
use crate::git;
use crate::github::{ACTION_OUTPUT, ERROR_LIMIT, LINE_LIMIT, Lists, Located, located, multiline};
use crate::projects::Projects;

/// Where the workflows are.
const FOLDER: &str = ".github/workflows/";
/// Most workflow files read, and the largest one.
const FILES_LIMIT: usize = 100;
const FILE_LIMIT: u64 = 256 << 10;
/// Most inputs of a workflow (GitHub's own limit is 25), and options of a choice.
const INPUTS_LIMIT: usize = 50;
const OPTIONS_LIMIT: usize = 100;
/// Most bytes of an input's description, and of all the values sent (GitHub's own limit is
/// 65,535 characters for the inputs; it also keeps `gh`'s arguments well within the OS's).
const DESCRIPTION_LIMIT: usize = 1024;
const VALUE_LIMIT: usize = 64 << 10;
/// How many times, and how long apart, GitHub is asked for the new run after it was started:
/// it lists a run a few seconds after the event.
const LOOKS: usize = 5;
pub const LOOK_EVERY: Duration = Duration::from_secs(2);

/// Answers `list_workflows`; it blocks while git reads them.
pub fn answer(projects: &Projects, request: Control) -> Vec<Control> {
    match request {
        Control::ListWorkflows { project, worktree } => {
            let (workflows, error) = match list(projects, &project, &worktree) {
                Ok((workflows, unread)) => (workflows, unread),
                Err(error) => (Vec::new(), Some(error)),
            };
            vec![Control::Workflows {
                project,
                worktree,
                workflows,
                error,
            }]
        }
        _ => Vec::new(),
    }
}

/// Answers `run_workflow`: starts it, then looks for its new run up to [`LOOKS`] times, `wait`
/// ([`LOOK_EVERY`]) apart, sleeping in between without holding a worker of the runtime; then
/// the run (when found) and the branch's list, as after a re-run. Each step that runs `gh` or
/// git blocks in `block_in_place`, so this runs on a multi-threaded runtime.
pub async fn run(
    gh: &Gh,
    projects: &Projects,
    lists: &Lists,
    request: Control,
    wait: Duration,
) -> Vec<Control> {
    let Control::RunWorkflow {
        project,
        workflow,
        branch,
        inputs,
    } = request
    else {
        return Vec::new();
    };
    let asked = (workflow.as_str(), branch.as_str(), inputs.as_slice());
    let started = tokio::task::block_in_place(|| start(gh, projects, &project, asked));
    let started = match started {
        Ok(started) => started,
        Err(message) => return vec![Control::WorkflowFailed { project, message }],
    };
    let mut run = None;
    // Without the runs before, a new one cannot be told apart: it is not looked for.
    let looks = match started.before.is_some() {
        true => LOOKS,
        false => 0,
    };
    for _ in 0..looks {
        tokio::time::sleep(wait).await;
        run = tokio::task::block_in_place(|| started.look());
        if run.is_some() {
            break;
        }
    }
    let message = format!("Started {workflow} on {branch}");
    let reply = Control::WorkflowStarted {
        project,
        branch: branch.clone(),
        run,
        message,
    };
    let at = &started.at;
    let again = || crate::actions::again(gh, projects, lists, at, run, Some(branch));
    std::iter::once(reply)
        .chain(tokio::task::block_in_place(again))
        .collect()
}

/// The workflows of the project `id` that can be run by hand, as its worktree `worktree`'s
/// `HEAD` has them, by file name (none before the first commit), and which files could not be
/// read, with why (R32.2.19).
fn list(
    projects: &Projects,
    id: &str,
    worktree: &str,
) -> Result<(Vec<Workflow>, Option<String>), String> {
    let (project, wt) = projects.holding(worktree).map_err(|err| err.to_string())?;
    if project.id != id {
        return Err(format!("{worktree} is not a worktree of {id}"));
    }
    let dir = Path::new(&wt.path);
    let args = ["ls-tree", "-z", "--name-only", "HEAD", "--", FOLDER];
    let out = match git::output(dir, &args, &[0]) {
        Ok(out) => out,
        // No `HEAD` yet: no workflow.
        Err(_) if unborn(dir) => return Ok((Vec::new(), None)),
        Err(err) => return Err(multiline(&err.to_string(), ERROR_LIMIT)),
    };
    let files = out.split(|&b| b == 0).filter_map(|path| {
        let path = std::str::from_utf8(path).ok()?;
        let file = path.strip_prefix(FOLDER)?;
        check_file(file).ok().map(|()| (path, file))
    });
    let mut unread = Vec::new();
    let mut workflows: Vec<Workflow> = files
        .take(FILES_LIMIT)
        .filter_map(|(path, file)| {
            let spec = format!("HEAD:{path}");
            let args = ["cat-file", "blob", spec.as_str()].map(std::ffi::OsStr::new);
            let read = git::run(dir, &args, &[], &[0], FILE_LIMIT).map_err(|e| e.to_string());
            match read.and_then(|bytes| parse(file, &bytes)) {
                Ok(workflow) => workflow,
                Err(why) => {
                    unread.push(format!("{file}: {why}"));
                    None
                }
            }
        })
        .collect();
    workflows.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.file.cmp(&b.file)));
    let unread = (!unread.is_empty()).then(|| {
        let unread = format!("Could not read {}", unread.join("; "));
        multiline(&unread, ERROR_LIMIT)
    });
    Ok((workflows, unread))
}

/// Whether the repository of the worktree at `dir` has no commit yet: its `HEAD` names none.
fn unborn(dir: &Path) -> bool {
    let args = ["rev-parse", "--verify", "--quiet", "HEAD"];
    // Exit 1, nothing printed: no such commit.
    git::output(dir, &args, &[0, 1]).is_ok_and(|out| out.is_empty())
}

/// A workflow file name `gh workflow run` takes: `[A-Za-z0-9._-]`, `.yml` or `.yaml`, never
/// read as an option or a path.
fn check_file(file: &str) -> Result<(), String> {
    let chars = file
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    let named = file.ends_with(".yml") || file.ends_with(".yaml");
    match chars && named && !file.starts_with(['-', '.']) && file.len() <= LINE_LIMIT {
        true => Ok(()),
        false => Err(format!("{file:?} is not a workflow of this repository")),
    }
}

/// The workflow in the YAML `bytes` of `.github/workflows/<file>` when it takes
/// `workflow_dispatch` (`on: workflow_dispatch`, a list holding it, or a map with its inputs);
/// an error when they are no YAML (R32.2.19).
fn parse(file: &str, bytes: &[u8]) -> Result<Option<Workflow>, String> {
    let yaml: Value =
        serde_norway::from_slice(bytes).map_err(|err| format!("not valid YAML: {err}"))?;
    Ok(dispatched(file, &yaml))
}

/// [`parse`]'s workflow in `yaml`.
fn dispatched(file: &str, yaml: &Value) -> Option<Workflow> {
    // YAML 1.1 reads a bare `on` as `true`.
    let on = yaml.get("on").or_else(|| yaml.get(Value::Bool(true)))?;
    let dispatch = |value: &Value| value.as_str() == Some("workflow_dispatch");
    let inputs = match on {
        Value::String(_) if dispatch(on) => None,
        Value::Sequence(events) if events.iter().any(dispatch) => None,
        Value::Mapping(events) => Some(events.get("workflow_dispatch")?),
        _ => return None,
    };
    let inputs = inputs
        .and_then(|d| d.get("inputs"))
        .and_then(Value::as_mapping);
    let inputs = inputs.into_iter().flatten().take(INPUTS_LIMIT);
    let name = yaml
        .get("name")
        .and_then(Value::as_str)
        .map(|n| clip(n, LINE_LIMIT));
    Some(Workflow {
        file: file.to_owned(),
        name: name
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| file.to_owned()),
        inputs: inputs
            .filter_map(|(name, spec)| input(name, spec))
            .collect(),
    })
}

/// A `workflow_dispatch` input, when its name is one [`check_name`] accepts.
fn input(name: &Value, spec: &Value) -> Option<WorkflowInput> {
    let name = name.as_str()?;
    check_name(name).ok()?;
    let text = |key: &str| spec.get(key).and_then(scalar);
    let options = spec.get("options").and_then(Value::as_sequence);
    let options = options.into_iter().flatten().filter_map(scalar);
    Some(WorkflowInput {
        name: name.to_owned(),
        description: multiline(&text("description").unwrap_or_default(), DESCRIPTION_LIMIT),
        required: spec.get("required").and_then(Value::as_bool) == Some(true),
        default: text("default").map(|d| clip(&d, LINE_LIMIT)),
        kind: match text("type").as_deref() {
            Some(kind @ ("boolean" | "choice" | "number" | "environment")) => kind.to_owned(),
            _ => "string".to_owned(),
        },
        options: options
            .take(OPTIONS_LIMIT)
            .map(|o| clip(&o, LINE_LIMIT))
            .collect(),
    })
}

/// A string, number or boolean as text.
fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// An input's name as GitHub allows them: letters, digits, `-` and `_`, starting with a
/// letter or `_`, at most 100 bytes.
fn check_name(name: &str) -> Result<(), String> {
    let first = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
    let chars = name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b));
    match first && chars && name.len() <= 100 {
        true => Ok(()),
        false => Err(format!("{name:?} is not an input name")),
    }
}

/// A workflow started by [`start`], whose run is looked for ([`Started::look`]).
struct Started<'a> {
    /// The project's repository, for the whole request (R32.2.6).
    at: Located<'a>,
    /// `gh run list` of the workflow's runs by hand on the branch.
    runs: Vec<String>,
    /// Those runs before the start; none when they could not be listed.
    before: Option<Vec<u64>>,
}

impl Started<'_> {
    /// The workflow's runs on the branch now, newest first.
    fn listed(&self) -> Result<Vec<u64>, String> {
        let args: Vec<&str> = self.runs.iter().map(String::as_str).collect();
        ids(&self.at.run(&args, ACTION_OUTPUT)?)
    }

    /// The first run listed now that was not there before the start, if any: one look.
    fn look(&self) -> Option<u64> {
        let before = self.before.as_ref()?;
        let now = self.listed().ok()?;
        now.into_iter().find(|id| !before.contains(id))
    }
}

/// Starts the workflow `file` on `branch` with `inputs` (`gh workflow run`), after listing the
/// runs it may have already, so that its new one can be told apart.
fn start<'a>(
    gh: &'a Gh,
    projects: &Projects,
    id: &str,
    (file, branch, inputs): (&str, &str, &[WorkflowValue]),
) -> Result<Started<'a>, String> {
    check_file(file)?;
    if inputs.len() > INPUTS_LIMIT {
        return Err(format!("At most {INPUTS_LIMIT} inputs can be given"));
    }
    let mut total = 0;
    for WorkflowValue { name, value } in inputs {
        check_name(name)?;
        if value.contains('\0') {
            return Err(format!("The value of {name} holds a NUL"));
        }
        total += value.len();
    }
    if total > VALUE_LIMIT {
        return Err("The inputs' values are over 64 KiB".to_owned());
    }
    let at = located(gh, projects, id)?;
    crate::worktree::check_branch(at.root(), branch)?;
    let repo = at.repo.arg();
    let runs = [
        "run",
        "list",
        "--repo",
        &repo,
        &format!("--workflow={file}"),
        &format!("--branch={branch}"),
        "--event=workflow_dispatch",
        "--limit",
        "20",
        "--json",
        "databaseId",
    ];
    let mut started = Started {
        runs: runs.map(str::to_owned).to_vec(),
        at,
        before: None,
    };
    started.before = started.listed().ok();
    let fields: Vec<String> = inputs
        .iter()
        .map(|WorkflowValue { name, value }| format!("{name}={value}"))
        .collect();
    let refs = format!("--ref={branch}");
    let mut args = vec!["workflow", "run", file, "--repo", &repo, &refs];
    for field in &fields {
        args.extend(["--raw-field", field.as_str()]);
    }
    started.at.run(&args, ACTION_OUTPUT)?;
    Ok(started)
}

/// The run ids of `gh run list --json databaseId`'s answer, newest first; an error when it is
/// no list (R32.2.19: an old run must never be taken for the new one).
fn ids(out: &[u8]) -> Result<Vec<u64>, String> {
    let list: Json =
        serde_json::from_slice(out).map_err(|err| format!("gh gave no runs: {err}"))?;
    let runs = list.as_array().ok_or("gh gave no runs")?;
    let ids = runs
        .iter()
        .filter_map(|run| run.get("databaseId")?.as_u64());
    Ok(ids.collect())
}

#[cfg(test)]
mod tests;

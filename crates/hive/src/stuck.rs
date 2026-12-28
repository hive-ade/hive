//! Which tool calls may make an agent look stuck (37.6), and from when. Conservative: a call left
//! out only means no sign. Reading and polling again is how an agent works, so they never count as
//! repeating; a wait (for a subagent, for the user, for a background command) is no long command.

use std::time::Duration;

use serde_json::Value;

use crate::fingerprint::shell;

/// The same call this many times within [`WINDOW`] is repeating.
pub const REPEATS: usize = 5;
pub const WINDOW: Duration = Duration::from_secs(3 * 60);

/// Programs that only read, or ask something else how it is.
const READS: &[&str] = &[
    "[", "cat", "cd", "curl", "cut", "date", "df", "diff", "du", "echo", "egrep", "fd", "fgrep",
    "file", "find", "grep", "head", "jq", "less", "ls", "lsof", "nc", "pgrep", "ping", "printf",
    "ps", "pwd", "rg", "sort", "stat", "tail", "test", "tr", "tree", "true", "type", "uniq",
    "wait", "wc", "wget", "which",
];

/// Programs that read with one of these as their command (`git -C /repo status`, `gh run view`).
const READS_WITH: &[(&str, &str)] = &[
    (
        "git",
        "blame cat-file describe diff fetch log ls-files ls-remote merge-base reflog rev-list \
         rev-parse show status",
    ),
    ("gh", "api checks diff list search status view watch"),
    ("docker", "images inspect logs ps stats top"),
    ("kubectl", "describe get logs status top wait"),
];

/// Words before a program that are not it.
const LEADING: &[&str] = &[
    "!", "command", "do", "else", "if", "sudo", "then", "time", "until", "while", "{",
];

/// Whether the same call again and again is worth a sign: a shell command that does more than
/// read or poll, or a change to a file. Any other tool may read (Hive cannot tell for an MCP
/// server's), so it is left out, and so is a call without its input (a payload too large to
/// forward): nothing tells it from another one.
pub fn repeats(tool: &str, input: Option<&Value>) -> bool {
    match shell(tool, input) {
        Some(command) => !looks(command),
        None => edits(tool) && input.is_some(),
    }
}

/// Whether `tool` changes a file.
pub fn edits(tool: &str) -> bool {
    matches!(tool, "Edit" | "MultiEdit" | "NotebookEdit" | "Write")
}

/// Whether a long call of `tool` is a command still running: not a wait for a subagent, for the
/// user or for what already runs in the background.
pub fn runs(tool: &str) -> bool {
    !matches!(
        tool,
        "Agent"
            | "AskUserQuestion"
            | "BashOutput"
            | "ExitPlanMode"
            | "Monitor"
            | "Sleep"
            | "Task"
            | "TaskOutput"
            | "Workflow"
    )
}

/// Whether a command line only reads or polls: it sleeps or watches anywhere, or every program in
/// it reads. Never a shell parser: quotes are not read, so a quoted `;` parts a command too.
fn looks(command: &str) -> bool {
    let command = command.replace("2>&1", " ");
    let polls = (command.split(|c: char| c.is_whitespace() || ";|&()`".contains(c)))
        .any(|word| matches!(word, "sleep" | "watch"));
    polls || command.split(['\n', ';', '|', '&']).all(reads)
}

/// Whether one program of a command line, with its arguments, only reads. No program at all (a
/// variable set, the end of a loop) does.
fn reads(part: &str) -> bool {
    let assigns = |word: &str| !word.starts_with('-') && word.contains('=');
    let words = part.split_whitespace();
    let mut words = words.skip_while(|word| LEADING.contains(word) || assigns(word));
    let Some(program) = words.next() else {
        return true;
    };
    let program = program.rsplit('/').next().unwrap_or(program);
    let with = READS_WITH.iter().find(|(name, _)| *name == program);
    READS.contains(&program)
        || matches!(program, "done" | "fi")
        || with.is_some_and(|(_, reading)| {
            let words = words.filter(|word| !word.starts_with('-'));
            // Past the values of the options before it.
            words
                .take(3)
                .any(|word| reading.split(' ').any(|r| r == word))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn bash(command: &str) -> bool {
        repeats("Bash", Some(&json!({ "command": command })))
    }

    #[test]
    fn a_command_that_does_something_repeats() {
        for command in [
            "cargo test",
            "cd app && bun test",
            "FOO=1 make -j4 2>&1 | tail -5",
            "/usr/bin/make",
            "git commit -m wip",
            "git -C /repo merge topic",
            "git add a b c status",
            "gh pr merge 3",
            "docker compose up -d",
            "kubectl apply -f x.yaml",
            "cat a; rm b",
            "for f in a b; do rm $f; done",
            "./catalog",
            "bun test --watch=false",
            "--odd=1 ls",
        ] {
            assert!(bash(command), "{command}");
        }
        assert!(repeats("PowerShell", Some(&json!({"command": "make"}))));
        for tool in ["Edit", "MultiEdit", "NotebookEdit", "Write"] {
            assert!(repeats(tool, Some(&json!({"file_path": "/a"}))), "{tool}");
            // Too large to forward: two different ones would read as the same.
            assert!(!repeats(tool, None), "{tool}");
        }
    }

    #[test]
    fn reading_and_polling_never_repeat() {
        for command in [
            "",
            " \n",
            "ls -la",
            "/bin/ls",
            "cat a.txt | grep x | wc -l",
            "cd /repo && git status 2>&1",
            "git -C /repo -c a.b=c log --oneline",
            "FOO=1",
            "FOO=1 ls",
            "time ls",
            "gh run view 12 --log",
            "gh pr checks",
            "docker ps",
            "kubectl rollout status x",
            "curl -s localhost:3000/health",
            "make check; sleep 5",
            "until make ready; do sleep 1; done",
            "while ! curl x; do true; done",
            "if ls; then ls; else ls; fi",
            "watch make",
            "(sleep 5)",
        ] {
            assert!(!bash(command), "{command}");
        }
        for tool in ["Read", "Grep", "WebFetch", "Agent", "mcp__db__query"] {
            assert!(!repeats(tool, Some(&json!({"command": "make"}))), "{tool}");
        }
        assert!(!repeats("Bash", None));
        assert!(!repeats("Bash", Some(&json!({"command": 3}))));
    }

    #[test]
    fn a_wait_is_no_running_command() {
        for tool in ["Bash", "PowerShell", "Edit", "WebFetch", "mcp__db__query"] {
            assert!(runs(tool), "{tool}");
        }
        for tool in [
            "Agent",
            "AskUserQuestion",
            "BashOutput",
            "ExitPlanMode",
            "Monitor",
            "Sleep",
            "Task",
            "TaskOutput",
            "Workflow",
        ] {
            assert!(!runs(tool), "{tool}");
        }
    }
}

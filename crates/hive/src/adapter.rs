//! Adapters translate raw provider hook payloads into the internal event model.

use hive_protocol::{AgentEvent, EventKind, Notification, Subagent};
use serde_json::Value;
use std::path::Path;

/// Longest activity kept, in characters.
const MAX_ACTIVITY: usize = 120;

/// Longest question kept (36.10), in characters.
const MAX_ASKS: usize = 200;

/// Longest teammate name kept, in characters (at most 256 bytes, the longest subagent id).
const MAX_TEAMMATE_NAME: usize = 64;

/// One adapter per agent provider (Claude Code today).
pub trait Adapter {
    /// Translates one hook call. The raw payload is kept in the event.
    fn translate(&self, event: &str, terminal_id: Option<String>, payload: Value) -> AgentEvent;
}

pub struct ClaudeCode;

impl Adapter for ClaudeCode {
    fn translate(&self, event: &str, terminal_id: Option<String>, payload: Value) -> AgentEvent {
        let field = |name: &str| payload.get(name).and_then(Value::as_str).map(str::to_owned);
        let tool = field("tool_name");
        let kind = match event {
            "SessionStart" => EventKind::SessionStarted,
            "UserPromptSubmit" => EventKind::PromptSubmitted,
            "PreToolUse" => EventKind::ToolStarted { tool },
            "PostToolUse" => EventKind::ToolFinished { tool },
            "PostToolUseFailure" => EventKind::ToolFailed { tool },
            "PermissionRequest" => EventKind::PermissionRequested { tool },
            "Notification" => EventKind::Notification {
                notification: notification(field("notification_type").unwrap_or_default()),
            },
            "Stop" => EventKind::TurnFinished,
            "StopFailure" => EventKind::TurnFailed {
                error: field("error"),
            },
            "SubagentStart" => EventKind::SubagentStarted,
            "SubagentStop" => EventKind::SubagentStopped,
            "TeammateIdle" => EventKind::TeammateIdled,
            "PreCompact" => EventKind::CompactStarted,
            "PostCompact" => EventKind::CompactFinished,
            "Elicitation" => EventKind::ElicitationRequested,
            "SessionEnd" => EventKind::SessionEnded {
                reason: field("reason"),
            },
            // Forwarded by `hive worktree hook-create`/`hook-remove` after their work; create
            // adds the path it printed as `worktree_path`.
            "WorktreeCreate" => EventKind::WorktreeCreated {
                name: field("name"),
                path: field("worktree_path"),
            },
            "WorktreeRemove" => EventKind::WorktreeRemoved {
                path: field("worktree_path"),
            },
            other => EventKind::Other {
                event: other.to_owned(),
            },
        };
        let activity = match &kind {
            EventKind::ToolStarted { tool: Some(tool) }
            | EventKind::PermissionRequested { tool: Some(tool) } => Some(activity(tool, &payload)),
            EventKind::CompactStarted => Some("Compacting".to_owned()),
            _ => None,
        };
        let asks = asks(&kind, &payload);
        AgentEvent {
            provider: "claude-code".to_owned(),
            terminal_id,
            session_id: field("session_id"),
            subagent: field("agent_id").map(|id| Subagent {
                id,
                agent_type: field("agent_type"),
                teammate_name: field("teammate_name")
                    .map(|name| clip(&name, MAX_TEAMMATE_NAME))
                    .filter(|name| !name.is_empty()),
            }),
            cwd: field("cwd"),
            kind,
            activity,
            asks,
            raw: payload,
        }
    }
}

/// What a tool call does, from its untrusted `tool_input`: a file relative to the payload's
/// `cwd` when inside it, a Bash call's description (else its command's first line), a search
/// pattern, a subagent's description, else the tool's name. Control characters are dropped
/// and the text is cut at [`MAX_ACTIVITY`] characters.
fn activity(tool: &str, payload: &Value) -> String {
    let input = |name: &str| input(payload, name);
    let text = match tool {
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" | "Read" => file(payload).map(|short| {
            let verb = if tool == "Read" { "Reading" } else { "Editing" };
            format!("{verb} {short}")
        }),
        "Bash" => input("description")
            .or_else(|| input("command").and_then(|c| c.lines().find(|l| !l.trim().is_empty())))
            .map(str::to_owned),
        "Grep" | "Glob" => input("pattern").map(|p| format!("Searching {p}")),
        "Agent" | "Task" => input("description").map(str::to_owned),
        "AskUserQuestion" => Some("Asking a question".to_owned()),
        "ExitPlanMode" => Some("Plan ready for approval".to_owned()),
        _ => None,
    };
    clip(&text.unwrap_or_else(|| tool.to_owned()), MAX_ACTIVITY)
}

/// What the dialog an event opens asks (36.10), from its untrusted payload: a permission's
/// command, or its tool and file (else its tool), the first of the questions, the plan or an MCP
/// server's message; its first line with something to show, cleaned and cut at [`MAX_ASKS`]
/// characters. `None` for a dialog whose text is missing, and for any other event.
fn asks(kind: &EventKind, payload: &Value) -> Option<String> {
    let (tool, permission) = match kind {
        EventKind::ElicitationRequested => return first_line(payload.get("message")?.as_str()?),
        EventKind::ToolStarted { tool } => (tool.as_deref()?, false),
        EventKind::PermissionRequested { tool } => (tool.as_deref()?, true),
        _ => return None,
    };
    match tool {
        "AskUserQuestion" => {
            let question = payload.pointer("/tool_input/questions/0/question")?;
            first_line(question.as_str()?)
        }
        "ExitPlanMode" => first_line(input(payload, "plan")?),
        _ if !permission => None,
        "Bash" => (input(payload, "command").and_then(first_line)).or_else(|| first_line(tool)),
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" | "Read" => {
            let Some(file) = file(payload) else {
                return first_line(tool);
            };
            let words = tool.chars().chain([' ']).chain(file.chars());
            Some(clipped(words.map(spaced), MAX_ASKS))
        }
        _ => first_line(tool),
    }
}

/// The first line of `text` with something to show, made fit to ([`clip`]); it ends in "…" when
/// it is cut, or when another such line follows it.
pub(crate) fn first_line(text: &str) -> Option<String> {
    let mut lines = text.lines();
    let mut first = (lines.by_ref())
        .map(|line| clipped(line.chars().map(spaced), MAX_ASKS))
        .find(|line| !line.is_empty())?;
    let shows = |line: &str| line.chars().any(|c| !invisible(c) && !c.is_whitespace());
    if !first.ends_with('…') && lines.any(shows) {
        if first.chars().count() == MAX_ASKS {
            first.pop();
        }
        first.push('…');
    }
    Some(first)
}

/// A tab or a carriage return as the space it stands for, so the words beside it stay apart.
fn spaced(c: char) -> char {
    if matches!(c, '\t' | '\r') { ' ' } else { c }
}

/// The text `name` of a tool call's `tool_input`, when it is not blank.
fn input<'a>(payload: &'a Value, name: &str) -> Option<&'a str> {
    let value = payload.get("tool_input")?.get(name)?.as_str()?;
    Some(value).filter(|v| !v.trim().is_empty())
}

/// The file a tool call is about, relative to the payload's `cwd` when inside it.
fn file(payload: &Value) -> Option<&str> {
    let path = input(payload, "file_path").or_else(|| input(payload, "notebook_path"))?;
    let cwd = payload.get("cwd").and_then(Value::as_str);
    let short = cwd
        .and_then(|cwd| Path::new(path).strip_prefix(cwd).ok())
        .and_then(Path::to_str)
        .filter(|p| !p.is_empty());
    Some(short.unwrap_or(path))
}

/// Control characters, and the format, separator and filler characters that would make shown text
/// invisible or reorder it (zero-width, bidi controls, line/paragraph separators, BOM, soft hyphen,
/// variation selectors, blank Hangul fillers, the blank Braille pattern, inherent Khmer vowels,
/// shorthand and musical controls, interlinear annotations and the unassigned before them, tags and
/// the rest of their plane's ignorable characters, which can hide a text in one an agent reads,
/// 38.10).
pub fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00AD}'
                | '\u{034F}'
                | '\u{061C}'
                | '\u{115F}'
                | '\u{1160}'
                | '\u{17B4}'
                | '\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{2800}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{FFF0}'..='\u{FFFB}'
                | '\u{1BCA0}'..='\u{1BCA3}'
                | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0000}'..='\u{E0FFF}'
        )
}

/// Untrusted text made fit to show: control and invisible characters dropped, trimmed, and cut at `max`
/// characters (the last one becomes "…" when cut).
pub fn clip(text: &str, max: usize) -> String {
    clipped(text.chars(), max)
}

/// [`clip`] of `text`'s characters, only the ones kept copied: a payload's line may be megabytes.
fn clipped(text: impl Iterator<Item = char>, max: usize) -> String {
    let mut chars = text
        .filter(|&c| !invisible(c))
        .skip_while(|c| c.is_whitespace());
    let mut out: String = chars.by_ref().take(max).collect();
    if chars.any(|c| !c.is_whitespace()) {
        out.pop();
        out.push('…');
    } else {
        out.truncate(out.trim_end().len());
    }
    out
}

fn notification(kind: String) -> Notification {
    match kind.as_str() {
        "permission_prompt" => Notification::PermissionPrompt,
        "elicitation_dialog" => Notification::ElicitationDialog,
        "elicitation_url_dialog" => Notification::ElicitationUrlDialog,
        "elicitation_complete" => Notification::ElicitationComplete,
        "elicitation_response" => Notification::ElicitationResponse,
        "idle_prompt" => Notification::IdlePrompt,
        "agent_needs_input" => Notification::AgentNeedsInput,
        "quota_auto_resume_fired" => Notification::QuotaAutoResumeFired,
        "quota_auto_resume_stale" => Notification::QuotaAutoResumeStale,
        "quota_auto_resume_disabled" => Notification::QuotaAutoResumeDisabled,
        _ => Notification::Other(kind),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn kind(event: &str, payload: Value) -> EventKind {
        ClaudeCode.translate(event, None, payload).kind
    }

    #[test]
    fn common_fields_and_raw_payload_are_kept() {
        let payload = json!({
            "session_id": "abc", "cwd": "/repo/.claude/worktrees/x",
            "hook_event_name": "SessionStart", "source": "startup"
        });
        let event = ClaudeCode.translate("SessionStart", Some("7".into()), payload.clone());
        assert_eq!(
            event,
            AgentEvent {
                provider: "claude-code".into(),
                terminal_id: Some("7".into()),
                session_id: Some("abc".into()),
                subagent: None,
                cwd: Some("/repo/.claude/worktrees/x".into()),
                kind: EventKind::SessionStarted,
                activity: None,
                asks: None,
                raw: payload,
            }
        );
    }

    #[test]
    fn subagent_comes_from_agent_id_and_type() {
        let event = ClaudeCode.translate(
            "SubagentStart",
            None,
            json!({"agent_id": "a1", "agent_type": "Explore"}),
        );
        assert_eq!(event.kind, EventKind::SubagentStarted);
        assert_eq!(
            event.subagent,
            Some(Subagent {
                id: "a1".into(),
                agent_type: Some("Explore".into()),
                teammate_name: None,
            })
        );
    }

    #[test]
    fn a_teammate_going_idle_is_mapped_with_its_agent_id_and_name() {
        let event = ClaudeCode.translate(
            "TeammateIdle",
            None,
            json!({"session_id": "lead", "agent_id": "t1", "teammate_name": "researcher"}),
        );
        assert_eq!(event.kind, EventKind::TeammateIdled);
        assert_eq!(event.session_id.as_deref(), Some("lead"));
        assert_eq!(
            event.subagent,
            Some(Subagent {
                id: "t1".into(),
                agent_type: None,
                teammate_name: Some("researcher".into()),
            })
        );
        // Without its `agent_id` (the docs say it may be absent) no subagent is named.
        let bare = json!({"session_id": "lead", "teammate_name": "researcher"});
        let event = ClaudeCode.translate("TeammateIdle", None, bare);
        assert_eq!(event.kind, EventKind::TeammateIdled);
        assert_eq!(event.subagent, None);
    }

    #[test]
    fn a_teammate_name_is_untrusted_text() {
        let name = |value: Value| {
            let payload = json!({"agent_id": "t1", "teammate_name": value});
            let event = ClaudeCode.translate("TeammateIdle", None, payload);
            event.subagent.unwrap().teammate_name
        };
        assert_eq!(
            name(json!(" re\u{1b}[31m\u{202E}search\n ")),
            Some("re[31msearch".to_owned())
        );
        let exact = "x".repeat(MAX_TEAMMATE_NAME);
        assert_eq!(name(json!(exact.clone())), Some(exact));
        let cut = name(json!("y".repeat(MAX_TEAMMATE_NAME + 1))).unwrap();
        assert_eq!(cut.chars().count(), MAX_TEAMMATE_NAME);
        assert!(cut.ends_with("y…"));
        // Nothing left to show, or no text at all, is no name.
        assert_eq!(name(json!("\u{200B}\t ")), None);
        assert_eq!(name(json!(3)), None);
    }

    #[test]
    fn agent_type_without_agent_id_is_not_a_subagent() {
        let event = ClaudeCode.translate("SessionStart", None, json!({"agent_type": "reviewer"}));
        assert_eq!(event.subagent, None);
    }

    #[test]
    fn tool_events_carry_the_tool_name() {
        let bash = || Some("Bash".to_owned());
        let p = json!({"tool_name": "Bash"});
        assert_eq!(
            kind("PreToolUse", p.clone()),
            EventKind::ToolStarted { tool: bash() }
        );
        assert_eq!(
            kind("PostToolUse", p.clone()),
            EventKind::ToolFinished { tool: bash() }
        );
        assert_eq!(
            kind("PostToolUseFailure", p.clone()),
            EventKind::ToolFailed { tool: bash() }
        );
        assert_eq!(
            kind("PermissionRequest", p),
            EventKind::PermissionRequested { tool: bash() }
        );
    }

    fn activity_of(event: &str, tool: &str, input: Value) -> Option<String> {
        let payload = json!({"tool_name": tool, "tool_input": input, "cwd": "/repo/w"});
        ClaudeCode.translate(event, None, payload).activity
    }

    fn doing(tool: &str, input: Value) -> String {
        activity_of("PreToolUse", tool, input).unwrap()
    }

    #[test]
    fn tool_calls_describe_their_files_relative_to_cwd() {
        assert_eq!(
            doing("Edit", json!({"file_path": "/repo/w/src/x.ts"})),
            "Editing src/x.ts"
        );
        for tool in ["Write", "MultiEdit"] {
            assert_eq!(doing(tool, json!({"file_path": "/repo/w/a"})), "Editing a");
        }
        assert_eq!(
            doing("NotebookEdit", json!({"notebook_path": "/repo/w/n.ipynb"})),
            "Editing n.ipynb"
        );
        assert_eq!(
            doing("Read", json!({"file_path": "/repo/wx/a"})),
            "Reading /repo/wx/a"
        );
        assert_eq!(
            doing("Read", json!({"file_path": "/repo/w"})),
            "Reading /repo/w"
        );
        let no_cwd = json!({"tool_name": "Read", "tool_input": {"file_path": "/repo/w/a"}});
        let event = ClaudeCode.translate("PreToolUse", None, no_cwd);
        assert_eq!(event.activity.as_deref(), Some("Reading /repo/w/a"));
    }

    #[test]
    fn tool_calls_describe_commands_searches_and_subagents() {
        let bash = |input| doing("Bash", input);
        assert_eq!(
            bash(json!({"command": "cargo test", "description": "Run tests"})),
            "Run tests"
        );
        assert_eq!(
            bash(json!({"command": "\n  cargo test\necho", "description": " "})),
            "cargo test"
        );
        assert_eq!(
            doing("Grep", json!({"pattern": "fn main"})),
            "Searching fn main"
        );
        assert_eq!(
            doing("Glob", json!({"pattern": "**/*.rs"})),
            "Searching **/*.rs"
        );
        assert_eq!(
            doing("Agent", json!({"description": "Find bugs"})),
            "Find bugs"
        );
        assert_eq!(doing("Task", json!({"description": "Plan"})), "Plan");
    }

    #[test]
    fn other_or_malformed_tool_calls_show_the_tool_name() {
        assert_eq!(doing("WebFetch", json!({"url": "https://x"})), "WebFetch");
        assert_eq!(doing("Bash", json!({"command": 3})), "Bash");
        assert_eq!(doing("Edit", json!("not an object")), "Edit");
        for tool in ["Read", "Grep", "Agent"] {
            assert_eq!(doing(tool, json!({})), tool);
        }
    }

    #[test]
    fn activity_is_cleaned_and_limited() {
        let long = "x".repeat(500);
        let text = doing("Bash", json!({ "description": long }));
        assert_eq!(text.chars().count(), 120);
        assert!(text.ends_with("x…"));
        let exact = "y".repeat(120);
        assert_eq!(
            doing("Bash", json!({ "description": exact.clone() })),
            exact
        );
        assert_eq!(
            doing("Bash", json!({"description": "a\u{1b}[31mb\tc\r"})),
            "a[31mbc"
        );
    }

    #[test]
    fn clip_trims_before_counting() {
        assert_eq!(clip("  \u{7}ab  ", 2), "ab");
        assert_eq!(clip(" abc ", 2), "a…");
        assert_eq!(clip("ab \u{200B} ", 3), "ab");
        assert_eq!(clip("ab  c", 3), "ab…");
        assert_eq!(clip("\t\n", 5), "");
        assert_eq!(clip("\u{200B}\u{FEFF}\u{2028}", 5), "");
        assert_eq!(
            clip("a\u{202E}b\u{2066}c\u{200F}\u{206F}\u{2060}", 5),
            "abc"
        );
        // Each end of each range the shown text cannot hold, alone: nothing is left of it.
        for c in [
            '\u{00AD}',
            '\u{034F}',
            '\u{061C}',
            '\u{115F}',
            '\u{1160}',
            '\u{17B4}',
            '\u{17B5}',
            '\u{180B}',
            '\u{180F}',
            '\u{2800}',
            '\u{3164}',
            '\u{FE00}',
            '\u{FE0F}',
            '\u{FFA0}',
            '\u{FFF0}',
            '\u{FFFB}',
            '\u{1BCA0}',
            '\u{1BCA3}',
            '\u{1D173}',
            '\u{1D17A}',
            '\u{E0000}',
            '\u{E007F}',
            '\u{E0100}',
            '\u{E0FFF}',
        ] {
            assert_eq!(clip(&format!("{c}{c}"), 5), "", "{:X}", c as u32);
            assert_eq!(clip(&format!("a{c}b"), 5), "ab", "{:X}", c as u32);
        }
        // Their neighbours are text.
        for c in [
            '\u{00AE}',
            '\u{034E}',
            '\u{115E}',
            '\u{1161}',
            '\u{17B6}',
            '\u{1810}',
            '\u{2801}',
            '\u{3165}',
            '\u{FE10}',
            '\u{FFA1}',
            '\u{FFEF}',
            '\u{FFFC}',
            '\u{1BCA4}',
            '\u{1D17B}',
        ] {
            assert_eq!(clip(&c.to_string(), 5), c.to_string(), "{:X}", c as u32);
        }
    }

    #[test]
    fn only_tool_starts_and_permission_requests_have_an_activity() {
        let input = json!({"description": "Run"});
        assert_eq!(
            activity_of("PermissionRequest", "Bash", input.clone()).as_deref(),
            Some("Run")
        );
        for event in ["PostToolUse", "PostToolUseFailure", "Stop"] {
            assert_eq!(activity_of(event, "Bash", input.clone()), None, "{event}");
        }
        let nameless = ClaudeCode.translate("PreToolUse", None, json!({"tool_input": input}));
        assert_eq!(nameless.activity, None);
    }

    #[test]
    fn simple_events_map_one_to_one() {
        assert_eq!(
            kind("UserPromptSubmit", json!({})),
            EventKind::PromptSubmitted
        );
        assert_eq!(kind("Stop", json!({})), EventKind::TurnFinished);
        assert_eq!(kind("SubagentStop", json!({})), EventKind::SubagentStopped);
        let compact =
            json!({"session_id": "s", "hook_event_name": "PreCompact", "trigger": "auto"});
        let started = ClaudeCode.translate("PreCompact", None, compact);
        assert_eq!(started.kind, EventKind::CompactStarted);
        assert_eq!(started.activity.as_deref(), Some("Compacting"));
        let finished = ClaudeCode.translate("PostCompact", None, json!({"trigger": "manual"}));
        assert_eq!(finished.kind, EventKind::CompactFinished);
        assert_eq!(finished.activity, None);
        let form = json!({"mcp_server_name": "db", "mode": "form", "message": "Name?"});
        assert_eq!(kind("Elicitation", form), EventKind::ElicitationRequested);
    }

    fn asks_of(event: &str, tool: &str, input: Value) -> Option<String> {
        let payload = json!({"tool_name": tool, "tool_input": input, "cwd": "/repo/w"});
        ClaudeCode.translate(event, None, payload).asks
    }

    /// What a permission for a call of `tool` asks.
    fn permission(tool: &str, input: Value) -> String {
        asks_of("PermissionRequest", tool, input).unwrap()
    }

    #[test]
    fn a_permission_asks_its_command_its_file_or_its_tool() {
        let bash = |input| permission("Bash", input);
        // The command, never the description that hides it.
        let described = json!({"command": "rm -rf /tmp/x", "description": "Clean up"});
        assert_eq!(bash(described), "rm -rf /tmp/x");
        // Its first line, which says that more follows.
        assert_eq!(
            bash(json!({"command": "\n \t\n  make a\nmake b"})),
            "make a…"
        );
        // A line with nothing to show is neither its first nor more of it.
        let blank = "\u{200B}\u{202E}\nmake\n \t\r\n\u{FEFF}\n";
        assert_eq!(bash(json!({ "command": blank })), "make");
        assert_eq!(bash(json!({"command": "make …\nx"})), "make …");
        for tool in ["Edit", "Write", "MultiEdit", "Read"] {
            let file = json!({"file_path": "/repo/w/src/x.ts"});
            assert_eq!(permission(tool, file), format!("{tool} src/x.ts"));
        }
        let notebook = json!({"notebook_path": "/etc/n.ipynb"});
        assert_eq!(
            permission("NotebookEdit", notebook),
            "NotebookEdit /etc/n.ipynb"
        );
        let url = json!({"url": "https://x"});
        assert_eq!(permission("mcp__db__query", url), "mcp__db__query");
    }

    #[test]
    fn a_question_a_plan_and_a_form_ask_their_first_line() {
        let questions = json!({"questions": [
            {"question": "\nRed or blue?\n", "options": []},
            {"question": "Which size?"},
        ]});
        let plan = json!({"plan": "\n# Add a login\n1. Do it"});
        // The dialog opens with the tool call; its permission request says the same.
        for event in ["PreToolUse", "PermissionRequest"] {
            assert_eq!(
                asks_of(event, "AskUserQuestion", questions.clone()).as_deref(),
                Some("Red or blue?")
            );
            assert_eq!(
                asks_of(event, "ExitPlanMode", plan.clone()).as_deref(),
                Some("# Add a login…")
            );
        }
        let form = json!({"mcp_server_name": "db", "message": "Your name?\nPlease."});
        let form = ClaudeCode.translate("Elicitation", None, form);
        assert_eq!(form.asks.as_deref(), Some("Your name?…"));
    }

    #[test]
    fn a_missing_or_malformed_question_is_none_and_a_permission_falls_back_to_its_tool() {
        for input in [
            json!({}),
            json!("text"),
            json!(null),
            json!({"questions": []}),
            json!({"questions": {"question": "x"}}),
            json!({"questions": [{"question": 3}]}),
            json!({"questions": [{"question": " \n\u{200B}"}]}),
        ] {
            let asked = asks_of("PreToolUse", "AskUserQuestion", input.clone());
            assert_eq!(asked, None, "{input}");
        }
        for input in [
            json!({}),
            json!({"plan": 3}),
            json!({"plan": "\n \u{FEFF}\n"}),
        ] {
            let asked = asks_of("PermissionRequest", "ExitPlanMode", input.clone());
            assert_eq!(asked, None, "{input}");
        }
        for message in [json!({}), json!({"message": 3}), json!({"message": "\n"})] {
            let form = ClaudeCode.translate("Elicitation", None, message.clone());
            assert_eq!(form.asks, None, "{message}");
        }
        for command in [json!(3), json!(""), json!("\u{200B}\n")] {
            assert_eq!(permission("Bash", json!({ "command": command })), "Bash");
        }
        for tool in ["Edit", "Read"] {
            assert_eq!(permission(tool, json!({"file_path": ["x"]})), tool);
        }
        // Nothing but invisible characters in its name either.
        assert_eq!(asks_of("PermissionRequest", "\u{202E}", json!({})), None);
        assert_eq!(
            asks_of("PermissionRequest", "\u{202E}Edit", json!({})),
            Some("Edit".into())
        );
    }

    #[test]
    fn a_question_is_cleaned_and_cut_at_200_characters() {
        let bash = |command: String| permission("Bash", json!({ "command": command }));
        assert_eq!(
            bash("echo \u{1b}[31ma\u{202E}b\u{2066}c\t\r".into()),
            "echo [31mabc"
        );
        // A tab or a carriage return keeps the words apart, so nothing hides behind one.
        assert_eq!(bash("a\tb\rc".into()), "a b c");
        let exact = "é".repeat(200);
        assert_eq!(bash(exact.clone()), exact);
        // The mark of more lines is within the 200 too.
        let more = "é".repeat(199) + "…";
        assert_eq!(bash(exact.clone() + "\nmake"), more);
        assert_eq!(bash("é".repeat(199) + "\nmake"), more);
        assert_eq!(bash("é".repeat(198) + "\nmake"), "é".repeat(198) + "…");
        // Huge, on one line or in a huge number of them.
        let cut = bash("é".repeat(2_000_000));
        assert_eq!(cut.chars().count(), 200);
        assert!(cut.ends_with("é…"));
        assert_eq!(bash("\n".repeat(1_000_000) + "make"), "make");
        let path = json!({"file_path": format!("/repo/w/a\n{}", "b".repeat(500))});
        let edit = permission("Edit", path);
        assert!(edit.starts_with("Edit abb") && edit.ends_with("b…"));
        assert_eq!(edit.chars().count(), 200);
        assert_eq!(permission("Read", json!({"file_path": "a\tb"})), "Read a b");
        assert_eq!(permission(&"t".repeat(500), json!({})).chars().count(), 200);
    }

    #[test]
    fn only_an_event_that_opens_a_dialog_asks() {
        let input = json!({"command": "make", "message": "m", "plan": "p"});
        for event in [
            "PreToolUse",
            "PostToolUse",
            "PostToolUseFailure",
            "Stop",
            "Notification",
        ] {
            assert_eq!(asks_of(event, "Bash", input.clone()), None, "{event}");
        }
        let nameless = json!({"tool_input": input});
        let nameless = ClaudeCode.translate("PermissionRequest", None, nameless);
        assert_eq!(nameless.asks, None);
    }

    #[test]
    fn questions_and_plans_say_what_they_wait_for() {
        let question = json!({"questions": [{"question": "Red or blue?", "options": []}]});
        assert_eq!(doing("AskUserQuestion", question), "Asking a question");
        let plan = json!({"plan": "1. Append \"planned\"."});
        assert_eq!(doing("ExitPlanMode", plan), "Plan ready for approval");
        assert_eq!(
            activity_of("PermissionRequest", "ExitPlanMode", json!({})).as_deref(),
            Some("Plan ready for approval")
        );
    }

    #[test]
    fn failure_and_end_carry_their_reason() {
        assert_eq!(
            kind("StopFailure", json!({"error": "rate_limit"})),
            EventKind::TurnFailed {
                error: Some("rate_limit".into())
            }
        );
        assert_eq!(
            kind("SessionEnd", json!({"reason": "prompt_input_exit"})),
            EventKind::SessionEnded {
                reason: Some("prompt_input_exit".into())
            }
        );
    }

    #[test]
    fn worktree_events_carry_name_and_path() {
        let event = ClaudeCode.translate(
            "WorktreeCreate",
            None,
            json!({"name": "n", "worktree_path": "/r/.claude/worktrees/n", "agent_id": "a1"}),
        );
        assert_eq!(
            event.kind,
            EventKind::WorktreeCreated {
                name: Some("n".into()),
                path: Some("/r/.claude/worktrees/n".into())
            }
        );
        assert_eq!(event.subagent.map(|s| s.id), Some("a1".into()));
        assert_eq!(
            kind("WorktreeRemove", json!({"worktree_path": "/w"})),
            EventKind::WorktreeRemoved {
                path: Some("/w".into())
            }
        );
    }

    #[test]
    fn notifications_map_by_type() {
        let n = |t: &str, notification| {
            assert_eq!(
                kind("Notification", json!({"notification_type": t})),
                EventKind::Notification { notification }
            );
        };
        n("permission_prompt", Notification::PermissionPrompt);
        n("elicitation_dialog", Notification::ElicitationDialog);
        n("idle_prompt", Notification::IdlePrompt);
        n("agent_needs_input", Notification::AgentNeedsInput);
        n("elicitation_url_dialog", Notification::ElicitationUrlDialog);
        n("elicitation_complete", Notification::ElicitationComplete);
        n("elicitation_response", Notification::ElicitationResponse);
        n(
            "quota_auto_resume_fired",
            Notification::QuotaAutoResumeFired,
        );
        n(
            "quota_auto_resume_stale",
            Notification::QuotaAutoResumeStale,
        );
        n(
            "quota_auto_resume_disabled",
            Notification::QuotaAutoResumeDisabled,
        );
        n("auth_success", Notification::Other("auth_success".into()));
    }

    #[test]
    fn notification_without_type_is_other() {
        assert_eq!(
            kind("Notification", json!({})),
            EventKind::Notification {
                notification: Notification::Other(String::new())
            }
        );
    }

    #[test]
    fn unknown_events_and_non_object_payloads_are_kept_as_other() {
        let event = ClaudeCode.translate("CwdChanged", None, json!("not an object"));
        assert_eq!(
            event.kind,
            EventKind::Other {
                event: "CwdChanged".into()
            }
        );
        assert_eq!(event.session_id, None);
        assert_eq!(event.raw, json!("not an object"));
    }
}

//! What a hook payload says its session or subagent runs with (36.18): the model, that model's
//! context window and the effort level (Claude Code 2.1.345 or later sends all three on its tool
//! and turn events, older ones only the effort or none). Untrusted: each is checked alone, and one
//! that is malformed or out of bounds counts as missing, never taking the others with it.

use hive_protocol::{AgentEvent, Effort, EventKind};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::transcript::TOKEN_LIMIT;

/// Longest model id kept, in bytes.
const MODEL_LIMIT: usize = 128;

/// The model, its window and the effort of one payload, each when it is there and whole.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Running {
    pub model: Option<String>,
    /// `context_window.context_window_size`, in tokens.
    pub window: Option<u64>,
    pub effort: Option<Effort>,
}

/// A model id fit to show: at most [`MODEL_LIMIT`] bytes, without control or invisible
/// characters, not empty.
pub fn model(id: &str) -> Option<String> {
    let clean = (id.len() <= MODEL_LIMIT).then(|| crate::adapter::clip(id, MODEL_LIMIT));
    clean.filter(|id| !id.is_empty())
}

impl Running {
    pub fn of(payload: &Value) -> Self {
        let window = payload.pointer("/context_window/context_window_size");
        let effort = payload.pointer("/effort/level");
        Self {
            model: (payload.get("model").and_then(Value::as_str)).and_then(model),
            window: (window.and_then(Value::as_u64)).filter(|n| (1..=TOKEN_LIMIT).contains(n)),
            effort: effort.and_then(|level| Effort::deserialize(level).ok()),
        }
    }

    /// As the payload's own fields, for `slim`: nothing else of them crosses the socket.
    pub fn fields(self) -> Map<String, Value> {
        let size = |n: u64| json!({ "context_window_size": n });
        let fields = [
            ("model", self.model.map(Value::String)),
            ("context_window", self.window.map(size)),
            ("effort", self.effort.map(|level| json!({ "level": level }))),
        ];
        (fields.into_iter())
            .filter_map(|(key, value)| Some((key.to_owned(), value?)))
            .collect()
    }
}

/// The effort after `event`, whose payload says `said`, `known` being the one before it. Claude
/// Code gives it on every tool call and end of a turn of a model with effort, so one of those
/// without it (or with a level Hive does not know) has none; any other event leaves it, as does a
/// payload cut for its size (`hive_error`).
pub fn effort_after(
    event: &AgentEvent,
    said: Option<Effort>,
    known: Option<Effort>,
) -> Option<Effort> {
    let always = matches!(
        event.kind,
        EventKind::ToolStarted { .. }
            | EventKind::ToolFinished { .. }
            | EventKind::TurnFinished
            | EventKind::SubagentStopped
    );
    if always && event.raw.get("hive_error").is_none() {
        said
    } else {
        said.or(known)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::{Adapter, ClaudeCode};

    /// As https://code.claude.com/docs/en/hooks gives the fields ("Common input fields").
    fn payload() -> Value {
        json!({
            "model": "claude-opus-4-6[1m]",
            "context_window": {"context_window_size": 1_000_000},
            "effort": {"level": "high"},
        })
    }

    #[test]
    fn a_payload_gives_its_model_window_and_effort_and_an_older_one_none() {
        let running = Running {
            model: Some("claude-opus-4-6[1m]".into()),
            window: Some(1_000_000),
            effort: Some(Effort::High),
        };
        assert_eq!(Running::of(&payload()), running);
        assert_eq!(Value::Object(running.fields()), payload());
        assert_eq!(Running::of(&json!({"session_id": "s"})), Running::default());
        assert_eq!(Running::of(&json!("not an object")), Running::default());
        assert!(Running::default().fields().is_empty());
    }

    #[test]
    fn a_malformed_field_is_missing_and_leaves_the_others() {
        let with = |key: &str, value: Value| {
            let mut payload = payload();
            payload[key] = value;
            Running::of(&payload)
        };
        let whole = Running::of(&payload());
        for model in [json!(3), json!(""), json!(" \u{202e}\n"), json!({})] {
            let expected = Running {
                model: None,
                ..whole.clone()
            };
            assert_eq!(with("model", model), expected);
        }
        let window = |n: Value| with("context_window", json!({ "context_window_size": n }));
        for absurd in [json!(0), json!(-1), json!(1.5), json!("200000")] {
            assert_eq!(window(absurd).window, None);
        }
        assert_eq!(window(json!(1)).window, Some(1));
        assert_eq!(window(json!(TOKEN_LIMIT)).window, Some(TOKEN_LIMIT));
        let past = window(json!(TOKEN_LIMIT + 1));
        assert_eq!((past.window, past.model), (None, whole.model.clone()));
        assert_eq!(with("context_window", json!(200_000)).window, None);
        for effort in [json!({"level": "HIGH"}), json!({"level": 3}), json!("high")] {
            let expected = Running {
                effort: None,
                ..whole.clone()
            };
            assert_eq!(with("effort", effort), expected);
        }
        for (level, effort) in [
            ("low", Effort::Low),
            ("medium", Effort::Medium),
            ("high", Effort::High),
            ("xhigh", Effort::Xhigh),
            ("max", Effort::Max),
        ] {
            let running = with("effort", json!({ "level": level }));
            assert_eq!(running.effort, Some(effort), "{level}");
        }
    }

    #[test]
    fn a_model_id_is_cleaned_and_a_long_one_dropped() {
        let hidden = " claude\u{1b}-\u{200b}opus\u{202e}\n";
        assert_eq!(model(hidden).as_deref(), Some("claude-opus"));
        let longest = "m".repeat(MODEL_LIMIT);
        assert_eq!(model(&longest), Some(longest.clone()));
        assert_eq!(model(&format!("{longest}m")), None);
        // In bytes.
        assert_eq!(model(&"é".repeat(MODEL_LIMIT / 2 + 1)), None);
    }

    #[test]
    fn an_effort_ends_with_a_tool_call_or_a_turn_without_it() {
        let after = |name: &str, extra: Value| {
            let event = ClaudeCode.translate(name, None, extra);
            let said = Running::of(&event.raw).effort;
            effort_after(&event, said, Some(Effort::Low))
        };
        let always = ["PreToolUse", "PostToolUse", "Stop", "SubagentStop"];
        for name in always {
            assert_eq!(after(name, json!({})), None, "{name}");
            // Cut for its size: it says nothing of the effort.
            let cut = json!({"hive_error": "too large"});
            assert_eq!(after(name, cut), Some(Effort::Low), "{name}");
        }
        for name in ["PermissionRequest", "UserPromptSubmit", "StopFailure"] {
            assert_eq!(after(name, json!({})), Some(Effort::Low), "{name}");
        }
        let max = json!({"effort": {"level": "max"}});
        for name in always.into_iter().chain(["PermissionRequest"]) {
            assert_eq!(after(name, max.clone()), Some(Effort::Max), "{name}");
        }
    }
}

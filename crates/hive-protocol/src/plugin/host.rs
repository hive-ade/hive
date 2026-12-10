//! The frames between the service and a plugin's process, `hive-plugins host` (31.2f,
//! `docs/spike/plugins.md` §4.5): the links' codec ([`crate::FrameCodec`]), each payload one
//! JSON message on a control frame of channel 0. The service sends [`ToPlugin`] (a call of the
//! plugin's code, or the answer to one of its host calls); the process sends [`FromPlugin`] (a
//! host call, or the answer to a call). Each side numbers its own requests.

use std::time::Duration;

use bytes::Bytes;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::{Frame, FrameError, FrameType};

/// Longest a command or an action may take, inside the plugin (spike §4.6).
pub const COMMAND_DEADLINE: Duration = Duration::from_secs(30);
/// Longest a render or an event may take, inside the plugin (spike §4.6).
pub const RENDER_DEADLINE: Duration = Duration::from_secs(2);

/// Where the user is when a call is made (spike §4.7; the WIT's `context`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginContext {
    /// The space's host alias; `None` on this Mac.
    pub host: Option<String>,
    /// The worktree in view, by its path.
    pub worktree: Option<String>,
}

/// An agent as the `agents` permission shows it (the WIT's `agent`, 31.2g).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PluginAgent {
    pub id: String,
    pub state: String,
    pub title: String,
    pub activity: String,
}

/// What a plugin subscribed to happened (spike §5.6; the WIT's `event`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PluginEvent {
    WorktreeShown,
    FileSaved { path: String },
    AgentState { agent: PluginAgent },
    Timer,
}

/// A call of a plugin's code: one of the WIT's exports, with its arguments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "function", content = "args", rename_all = "kebab-case")]
pub enum PluginCall {
    RunCommand {
        command: String,
        context: PluginContext,
    },
    RenderView {
        view: String,
        context: PluginContext,
    },
    /// A status item's text (31.2h).
    RenderStatus {
        view: String,
        context: PluginContext,
    },
    OnAction {
        view: String,
        action: String,
        context: PluginContext,
    },
    OnEvent {
        event: PluginEvent,
        context: PluginContext,
    },
}

impl PluginCall {
    /// Longest the call may take inside the plugin: a command or an action the user started
    /// [`COMMAND_DEADLINE`], a render or an event [`RENDER_DEADLINE`].
    pub fn deadline(&self) -> Duration {
        match self {
            PluginCall::RunCommand { .. } | PluginCall::OnAction { .. } => COMMAND_DEADLINE,
            PluginCall::RenderView { .. }
            | PluginCall::RenderStatus { .. }
            | PluginCall::OnEvent { .. } => RENDER_DEADLINE,
        }
    }

    /// Where the user is when it is made.
    pub fn context(&self) -> &PluginContext {
        match self {
            PluginCall::RunCommand { context, .. }
            | PluginCall::RenderView { context, .. }
            | PluginCall::RenderStatus { context, .. }
            | PluginCall::OnAction { context, .. }
            | PluginCall::OnEvent { context, .. } => context,
        }
    }
}

/// The host calls a plugin's process asks the service (31.2g, the WIT's `host` interface),
/// each with its JSON `args`: `log {level, message}`, `list-dir {worktree, path}`,
/// `read-file {worktree, path}`, `run {program, args, cwd}`, `list-agents {}`,
/// `notify {title, body}`, `get-setting {key}`, `storage-get {key}`, `storage-set {key, value}`,
/// `refresh-view {id}` (31.2h).
/// A refusal is an [`Answer::Error`] of [`DENIED`], [`UNSUPPORTED`] or [`TIMEOUT`]; any other
/// text of one says why it failed.
pub const HOST_CALLS: [&str; 10] = [
    "log",
    "list-dir",
    "read-file",
    "run",
    "list-agents",
    "notify",
    "get-setting",
    "storage-get",
    "storage-set",
    "refresh-view",
];
/// A host call's refusals, as [`Answer::Error`]'s text: not granted (or past the grant), not
/// here, longer than its limit.
pub const DENIED: &str = "denied";
pub const UNSUPPORTED: &str = "unsupported";
pub const TIMEOUT: &str = "timeout";

/// How a call or a host call ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// What it returned (`null` for nothing; a render's view items, a status item).
    Value(Json),
    /// It said why it could not (the plugin's own `err`, or a host call refused: `denied`,
    /// `unsupported`).
    Error(String),
    /// The plugin's code trapped (a crash: counted towards turning it off).
    Trap(String),
    /// The plugin's code ran past its deadline (which it names, `2s`) and was stopped.
    Timeout(String),
}

/// What the service sends a plugin's process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToPlugin {
    /// Calls the plugin's code; answered by [`FromPlugin::Result`] with the same `id`.
    /// `network`: the hosts the plugin is granted for this call (31.2g), which the process's
    /// `https-request` may reach (the process does the requests, so the service never does
    /// network, spike §4.2).
    Call {
        id: u64,
        call: PluginCall,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        network: Vec<String>,
    },
    /// The answer to the host call `id`.
    Result { id: u64, answer: Answer },
}

/// What a plugin's process sends the service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromPlugin {
    /// A host call of the plugin's code (one of [`HOST_CALLS`]; `https-request` is the
    /// process's own), answered by [`ToPlugin::Result`].
    Host { id: u64, call: String, args: Json },
    /// The answer to the call `id`.
    Result { id: u64, answer: Answer },
}

/// `message` as a frame: a control frame of channel 0.
pub fn frame(message: &impl Serialize) -> Frame {
    // Cannot fail: these messages hold only strings, numbers and JSON values.
    let payload = Bytes::from(serde_json::to_vec(message).unwrap_or_default());
    Frame {
        kind: FrameType::Control,
        channel: 0,
        payload,
    }
}

/// The message of `frame`: a control frame holding one.
pub fn message<T: for<'de> Deserialize<'de>>(frame: &Frame) -> Result<T, FrameError> {
    match frame.kind {
        FrameType::Control => Ok(serde_json::from_slice(&frame.payload)?),
        FrameType::Terminal | FrameType::Data => Err(FrameError::NotControl),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn context() -> PluginContext {
        PluginContext {
            host: Some("box".into()),
            worktree: Some("/w".into()),
        }
    }

    #[test]
    fn the_frames_are_tagged_json() {
        let cases = [
            (
                frame(&ToPlugin::Call {
                    id: 7,
                    call: PluginCall::RunCommand {
                        command: "restart".into(),
                        context: context(),
                    },
                    network: vec!["api.example.com".into()],
                }),
                json!({"type": "call", "id": 7, "call": {"function": "run-command", "args": {"command": "restart", "context": {"host": "box", "worktree": "/w"}}}, "network": ["api.example.com"]}),
            ),
            (
                frame(&ToPlugin::Call {
                    id: 1,
                    call: PluginCall::OnEvent {
                        event: PluginEvent::FileSaved {
                            path: "a.rs".into(),
                        },
                        context: PluginContext::default(),
                    },
                    network: Vec::new(),
                }),
                json!({"type": "call", "id": 1, "call": {"function": "on-event", "args": {"event": {"kind": "file-saved", "path": "a.rs"}, "context": {"host": null, "worktree": null}}}}),
            ),
            (
                frame(&ToPlugin::Result {
                    id: 2,
                    answer: Answer::Error("denied".into()),
                }),
                json!({"type": "result", "id": 2, "answer": {"error": "denied"}}),
            ),
            (
                frame(&FromPlugin::Host {
                    id: 3,
                    call: "log".into(),
                    args: json!({"level": "info", "message": "hi"}),
                }),
                json!({"type": "host", "id": 3, "call": "log", "args": {"level": "info", "message": "hi"}}),
            ),
            (
                frame(&FromPlugin::Result {
                    id: 4,
                    answer: Answer::Value(json!(null)),
                }),
                json!({"type": "result", "id": 4, "answer": {"value": null}}),
            ),
        ];
        for (frame, expected) in cases {
            assert_eq!((frame.kind, frame.channel), (FrameType::Control, 0));
            let got: Json = serde_json::from_slice(&frame.payload).unwrap();
            assert_eq!(got, expected);
        }
        let back: FromPlugin = message(&frame(&FromPlugin::Result {
            id: 5,
            answer: Answer::Trap("unreachable".into()),
        }))
        .unwrap();
        assert_eq!(
            back,
            FromPlugin::Result {
                id: 5,
                answer: Answer::Trap("unreachable".into()),
            }
        );
        let agent = PluginEvent::AgentState {
            agent: PluginAgent {
                id: "a".into(),
                ..PluginAgent::default()
            },
        };
        let call = ToPlugin::Call {
            id: 9,
            call: PluginCall::OnEvent {
                event: agent,
                context: context(),
            },
            network: vec!["*.example.com".into()],
        };
        assert_eq!(message::<ToPlugin>(&frame(&call)).unwrap(), call);
        let timeout = Answer::Timeout("did not answer".into());
        let text = serde_json::to_string(&timeout).unwrap();
        assert_eq!(text, r#"{"timeout":"did not answer"}"#);
        // Only a control frame holds a message.
        let terminal = Frame::terminal(0, "x");
        assert!(matches!(
            message::<ToPlugin>(&terminal),
            Err(FrameError::NotControl)
        ));
        let data = Frame::data(0, "x");
        assert!(matches!(
            message::<ToPlugin>(&data),
            Err(FrameError::NotControl)
        ));
        let junk = Frame {
            kind: FrameType::Control,
            channel: 0,
            payload: Bytes::from_static(b"{"),
        };
        assert!(matches!(
            message::<ToPlugin>(&junk),
            Err(FrameError::Json(_))
        ));
    }

    #[test]
    fn a_users_call_may_take_longer_than_a_render() {
        let context = PluginContext::default;
        let long = [
            PluginCall::RunCommand {
                command: "c".into(),
                context: context(),
            },
            PluginCall::OnAction {
                view: "v".into(),
                action: "a".into(),
                context: context(),
            },
        ];
        for call in long {
            assert_eq!(call.deadline(), Duration::from_secs(30));
        }
        let short = [
            PluginCall::RenderView {
                view: "v".into(),
                context: context(),
            },
            PluginCall::RenderStatus {
                view: "s".into(),
                context: context(),
            },
            PluginCall::OnEvent {
                event: PluginEvent::Timer,
                context: context(),
            },
        ];
        for call in short {
            assert_eq!(call.deadline(), Duration::from_secs(2));
        }
    }

    #[test]
    fn every_call_says_where_the_user_is() {
        let at = |worktree: &str| PluginContext {
            host: None,
            worktree: Some(worktree.into()),
        };
        let calls = [
            PluginCall::RunCommand {
                command: "c".into(),
                context: at("/a"),
            },
            PluginCall::RenderView {
                view: "v".into(),
                context: at("/b"),
            },
            PluginCall::OnAction {
                view: "v".into(),
                action: "a".into(),
                context: at("/c"),
            },
            PluginCall::OnEvent {
                event: PluginEvent::Timer,
                context: at("/d"),
            },
            PluginCall::RenderStatus {
                view: "s".into(),
                context: at("/e"),
            },
        ];
        let places = calls.each_ref().map(|call| call.context().clone());
        assert_eq!(places, [at("/a"), at("/b"), at("/c"), at("/d"), at("/e")]);
    }
}

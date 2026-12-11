use std::io::Cursor;

use hive_protocol::plugin::host::{PluginCall, PluginContext};
use serde_json::json;

use super::*;
use crate::components::{self, LOG, OK, TRAP};

/// What the service sent, as one stream of frames.
fn input(messages: &[ToPlugin]) -> Cursor<Vec<u8>> {
    let mut out = BytesMut::new();
    for message in messages {
        FrameCodec.encode(frame(message), &mut out).unwrap();
    }
    Cursor::new(out.to_vec())
}

/// A writer whose bytes the test reads afterwards.
#[derive(Clone, Default)]
struct Output(Arc<Mutex<Vec<u8>>>);

impl Write for Output {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Output {
    /// Every message written.
    fn messages(&self) -> Vec<FromPlugin> {
        let mut buf = BytesMut::from(&self.0.lock().unwrap()[..]);
        let mut messages = Vec::new();
        while let Some(frame) = FrameCodec.decode(&mut buf).unwrap() {
            messages.push(message(&frame).unwrap());
        }
        assert!(buf.is_empty());
        messages
    }
}

/// A writer that fails.
struct Closed;

impl Write for Closed {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn call(id: u64, command: &str) -> ToPlugin {
    ToPlugin::Call {
        id,
        call: PluginCall::RunCommand {
            command: command.into(),
            context: PluginContext::default(),
        },
        network: Vec::new(),
    }
}

fn result(id: u64, answer: Answer) -> FromPlugin {
    FromPlugin::Result { id, answer }
}

fn run(body: &str, messages: &[ToPlugin]) -> (Result<(), String>, Vec<FromPlugin>) {
    let output = Output::default();
    let done = served(
        &components::plugin(body),
        Link::new(input(messages), output.clone()),
    );
    (done, output.messages())
}

/// [`serve`] of the component `wasm` on `link`, within [`crate::bounded`]'s 20 s.
fn served(wasm: &[u8], link: Link) -> Result<(), String> {
    let runtime = Runtime::new(wasm).unwrap();
    crate::bounded(move || serve(&runtime, link))
}

/// Traps when the command's id is 4 bytes long; else answers `ok` the first time, and
/// `err("boom")` each time after: a call that finds the same instance can tell.
const ONCE: &str = "(if (i32.eq (local.get 1) (i32.const 4)) (then unreachable)) (if (i32.load8_u (i32.const 4000)) (then (return (i32.const 96)))) (i32.store8 (i32.const 4000) (i32.const 1)) i32.const 0";

#[test]
fn each_call_is_answered_in_turn_until_the_input_ends() {
    let (done, sent) = run(OK, &[call(1, "a"), call(2, "b")]);
    assert_eq!(done, Ok(()));
    let null = || Answer::Value(Json::Null);
    assert_eq!(sent, [result(1, null()), result(2, null())]);
    // Nothing at all: the service closed it at once.
    assert_eq!(run(OK, &[]), (Ok(()), vec![]));
}

#[test]
fn a_host_call_waits_for_its_answer() {
    let messages = [
        call(7, "go"),
        ToPlugin::Result {
            id: 1,
            answer: Answer::Value(Json::Null),
        },
        call(8, "go"),
        ToPlugin::Result {
            id: 2,
            answer: Answer::Error("denied".into()),
        },
    ];
    let (done, sent) = run(LOG, &messages);
    assert_eq!(done, Ok(()));
    let log = |id| FromPlugin::Host {
        id,
        call: "log".into(),
        args: json!({"level": "info", "message": "hello"}),
    };
    let null = || Answer::Value(Json::Null);
    let expected = [log(1), result(7, null()), log(2), result(8, null())];
    assert_eq!(sent, expected);
}

#[test]
fn an_instance_is_kept_until_it_traps() {
    let (done, sent) = run(
        ONCE,
        &[call(1, "a"), call(2, "a"), call(3, "trap"), call(4, "a")],
    );
    assert_eq!(done, Ok(()));
    let answers: Vec<_> = (sent.into_iter())
        .map(|message| match message {
            FromPlugin::Result { answer, .. } => answer,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(answers[0], Answer::Value(Json::Null));
    // The same instance remembers the first call.
    assert_eq!(answers[1], Answer::Error("boom".into()));
    assert!(matches!(&answers[2], Answer::Trap(why) if why.contains("unreachable")));
    // A new one does not.
    assert_eq!(answers[3], Answer::Value(Json::Null));
}

#[test]
fn a_plugin_that_cannot_start_answers_each_call_so() {
    let exports = components::EXPORTS.map(|(name, _)| name);
    let wasm = components::build(OK, &exports, Some("unreachable"), "");
    let output = Output::default();
    let link = Link::new(input(&[call(1, "a"), call(2, "a")]), output.clone());
    assert_eq!(served(&wasm, link), Ok(()));
    for (message, id) in output.messages().into_iter().zip([1, 2]) {
        let FromPlugin::Result {
            id: answered,
            answer: Answer::Trap(why),
        } = message
        else {
            panic!("{message:?}");
        };
        assert_eq!(answered, id);
        assert!(why.starts_with("it did not start: "), "{why}");
    }
}

#[test]
fn input_that_is_not_the_protocol_ends_it() {
    let stray = ToPlugin::Result {
        id: 5,
        answer: Answer::Value(Json::Null),
    };
    let (done, _) = run(OK, &[stray]);
    assert_eq!(done, Err("an answer to no host call (5)".into()));
    let ok = components::plugin(OK);
    let broken = |bytes: &[u8]| {
        let link = Link::new(Cursor::new(bytes.to_vec()), Output::default());
        served(&ok, link).unwrap_err()
    };
    let cut = broken(&[0, 0, 0, 0, 0, 0, 0, 0, 9, b'{']);
    assert_eq!(cut, "the frames broke: the input ended inside a frame");
    let junk = broken(&[0, 0, 0, 0, 0, 0, 0, 0, 1, b'{']);
    assert!(
        junk.starts_with("the frames broke: invalid control message"),
        "{junk}"
    );
    let unknown = broken(&[9, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(unknown, "the frames broke: unknown frame type 9");
}

#[test]
fn a_host_call_the_service_does_not_answer_ends_it() {
    // Another call instead of the answer.
    let (done, sent) = run(LOG, &[call(1, "go"), call(2, "go")]);
    let why = "the frames broke: the service did not answer the host call";
    assert_eq!(done, Err(why.into()));
    assert!(matches!(sent[..], [FromPlugin::Host { id: 1, .. }]));
    // An answer to another one.
    let wrong = ToPlugin::Result {
        id: 9,
        answer: Answer::Value(Json::Null),
    };
    assert_eq!(run(LOG, &[call(1, "go"), wrong]).0, Err(why.into()));
    // No more input.
    let (done, _) = run(LOG, &[call(1, "go")]);
    assert_eq!(done, Err("the frames broke: unexpected end of file".into()));
    // Its output gone.
    for body in [LOG, TRAP] {
        let link = Link::new(input(&[call(1, "go")]), Closed);
        let done = served(&components::plugin(body), link);
        assert_eq!(done, Err("the frames broke: broken pipe".into()));
    }
}

#[test]
fn an_answer_too_large_for_a_frame_is_an_error() {
    // A view of one text node of 1,000,000 NUL characters (memory grown, so zeros): within
    // what is copied out of the guest at once, but 6 MB of JSON.
    let mut data = components::Data::default();
    let (view, text) = data.raw_text(4);
    let body = format!(
        "(drop (memory.grow (i32.const 100))) (i32.store (i32.const {text}) (i32.const 1048576)) (i32.store (i32.const {}) (i32.const 1000000)) i32.const {view}",
        text + 4
    );
    let wasm = components::hostile(&[("render-view", body)], "", &data);
    let render = ToPlugin::Call {
        id: 1,
        call: PluginCall::RenderView {
            view: "v".into(),
            context: PluginContext::default(),
        },
        network: Vec::new(),
    };
    let output = Output::default();
    let done = served(&wasm, Link::new(input(&[render]), output.clone()));
    assert_eq!(done, Ok(()));
    let sent = output.messages();
    let [
        FromPlugin::Result {
            id: 1,
            answer: Answer::Error(why),
        },
    ] = &sent[..]
    else {
        panic!("{sent:?}");
    };
    assert!(why.starts_with("its answer could not be sent: "), "{why}");
}

use serde_json::json;

use super::*;
use crate::adapter::{Adapter, ClaudeCode};

const LONG: Duration = Duration::from_secs(20 * 60);
/// Second 0 on the wall clock and on the hooks'.
const WALL: u64 = 1_700_000_000_000;
const SENT: u64 = 1_000_000_000_000_000;

/// A span as `(what, start, end and its outcome)`, in seconds.
type Told = (String, u64, Option<(u64, Outcome)>);

/// A record fed by hook events, each at a second of its own.
struct Fed {
    spans: Spans,
    start: Instant,
}

impl Fed {
    fn new() -> Self {
        // Far enough from the machine's start for a moment before it.
        Self {
            spans: Spans::default(),
            start: Instant::now() + Duration::from_secs(3600),
        }
    }

    fn now(&self, secs: u64) -> Instant {
        self.start + Duration::from_secs(secs)
    }

    /// `sent` and received `came` seconds after the start.
    fn at(&self, sent: u64, came: u64) -> At {
        At {
            sent_ns: SENT + sent * 1_000_000_000,
            ms: WALL + came * 1000,
            now: self.now(came),
        }
    }

    /// One hook, received as it was sent, or later.
    fn late(&mut self, sent: u64, came: u64, name: &str, payload: Value) {
        let event = ClaudeCode.translate(name, None, payload);
        let at = self.at(sent, came);
        self.spans.follow(&event, at);
    }

    fn hook(&mut self, secs: u64, name: &str, payload: Value) {
        self.late(secs, secs, name, payload);
    }

    /// The start of a Bash call.
    fn bash(&mut self, secs: u64, id: &str, command: &str) {
        self.hook(secs, "PreToolUse", bash(id, command));
    }

    fn done(&mut self, secs: u64, id: &str) {
        self.hook(secs, "PostToolUse", bash(id, ""));
    }

    fn stuck(&self, secs: u64) -> Option<Stuck> {
        self.spans.stuck(None, LONG, self.now(secs))
    }

    fn told(&self, who: Option<&str>) -> Vec<Told> {
        let secs = |at: At| {
            let secs = (at.ms - WALL) / 1000;
            assert_eq!(at.now, self.now(secs), "the clocks part");
            secs
        };
        let what = |span: &Span| match &span.what {
            What::Turn { name, prompted } => {
                let name = name.as_deref().unwrap_or("-");
                format!("turn {name}{}", if *prompted { "" } else { " unprompted" })
            }
            What::Call(call) => call.tool.clone(),
            What::Compaction => "compaction".into(),
            What::Waiting(state) => format!("{state:?}"),
        };
        let end = |span: &Span| span.end.map(|end| (secs(end.at), end.outcome));
        (self.spans.of(who))
            .map(|span| (what(span), secs(span.start), end(span)))
            .collect()
    }

    fn call(&self, id: &str) -> &Call {
        let calls = self.spans.iter().filter_map(Span::call);
        let mut calls = calls.filter(|call| call.id.as_deref() == Some(id));
        calls.next().unwrap()
    }
}

fn bash(id: &str, command: &str) -> Value {
    json!({"tool_name": "Bash", "tool_use_id": id, "tool_input": {"command": command}})
}

/// `payload` as a hook of the subagent `id`, an Explore.
fn by(id: &str, mut payload: Value) -> Value {
    payload["agent_id"] = json!(id);
    payload["agent_type"] = json!("Explore");
    payload
}

fn turn(
    name: &str,
    start: u64,
    end: Option<(u64, Outcome)>,
) -> (String, u64, Option<(u64, Outcome)>) {
    (format!("turn {name}"), start, end)
}

fn span(what: &str, start: u64, end: Option<(u64, Outcome)>) -> Told {
    (what.into(), start, end)
}

use Outcome::{Failed, Interrupted, Ok as Fine, Unfinished};

#[test]
fn a_turn_its_calls_and_how_each_ended() {
    let mut fed = Fed::new();
    fed.hook(0, "UserPromptSubmit", json!({"prompt": "secret"}));
    fed.bash(1, "a", "make");
    let mut done = bash("a", "make");
    done["duration_ms"] = json!(1500);
    fed.hook(3, "PostToolUse", done);
    fed.bash(4, "b", "make");
    fed.hook(5, "PostToolUseFailure", bash("b", "make"));
    fed.bash(6, "c", "make");
    let mut stopped = bash("c", "make");
    stopped["is_interrupt"] = json!(true);
    fed.hook(7, "PostToolUseFailure", stopped);
    fed.bash(8, "d", "make");
    fed.hook(9, "Stop", json!({}));
    assert_eq!(
        fed.told(None),
        [
            turn("-", 0, Some((9, Fine))),
            span("Bash", 1, Some((3, Fine))),
            span("Bash", 4, Some((5, Failed))),
            span("Bash", 6, Some((7, Interrupted))),
            // Cancelled or refused: no hook ended it.
            span("Bash", 8, Some((9, Unfinished))),
        ]
    );
    assert_eq!(fed.call("a").duration_ms, Some(1500));
    assert_eq!(fed.call("b").duration_ms, None);
    // Never what a call or a prompt says.
    let printed = format!("{:?}", fed.spans);
    assert!(!printed.contains("make") && !printed.contains("secret"));
    fed.hook(10, "UserPromptSubmit", json!({}));
    fed.hook(11, "StopFailure", json!({"error": "rate_limit"}));
    assert_eq!(fed.told(None)[5], turn("-", 10, Some((11, Failed))));
}

#[test]
fn the_stamps_are_the_hooks_own() {
    let mut fed = Fed::new();
    fed.late(1, 2, "PreToolUse", bash("a", "make"));
    fed.late(5, 7, "PostToolUse", bash("a", "make"));
    let calls = fed.spans.iter().filter(|span| span.call().is_some());
    let stamps: Vec<_> = calls.map(|c| (c.start, c.end.unwrap().at)).collect();
    assert_eq!(stamps, [(fed.at(1, 2), fed.at(5, 7))]);
}

#[test]
fn an_end_that_comes_before_its_start_is_kept_with_it() {
    let mut fed = Fed::new();
    fed.hook(0, "UserPromptSubmit", json!({}));
    let mut done = bash("a", "");
    done["duration_ms"] = json!(2000);
    fed.hook(9, "PostToolUse", done);
    // Its start is known from how long it took, until its own hook comes.
    let known = span("Bash", 7, Some((9, Fine)));
    assert_eq!(fed.told(None)[1], known);
    fed.late(6, 10, "PreToolUse", bash("a", "make"));
    let ended = span("Bash", 6, Some((9, Fine)));
    assert_eq!(fed.told(None)[1], ended);
    assert_eq!(fed.told(None).len(), 2);
    // Each again changes nothing.
    fed.late(6, 11, "PreToolUse", bash("a", "make"));
    fed.late(9, 12, "PostToolUse", bash("a", "make"));
    fed.late(9, 12, "PostToolUseFailure", bash("a", "make"));
    assert_eq!(fed.told(None)[1..], [ended]);
    assert_eq!(fed.call("a").duration_ms, Some(2000));
}

#[test]
fn a_late_event_of_a_turn_that_is_over_opens_nothing() {
    let mut fed = Fed::new();
    fed.hook(0, "UserPromptSubmit", json!({}));
    fed.hook(5, "Stop", json!({}));
    fed.late(3, 6, "PreToolUse", bash("a", "make"));
    let turn = turn("-", 0, Some((5, Fine)));
    let unfinished = span("Bash", 6, Some((6, Unfinished)));
    assert_eq!(fed.told(None), [turn.clone(), unfinished]);
    // Its own end, later still, is believed.
    fed.late(4, 7, "PostToolUse", bash("a", "make"));
    assert_eq!(fed.told(None)[1], span("Bash", 6, Some((7, Fine))));
    // So is a prompt that comes after its turn's end.
    fed.late(1, 8, "UserPromptSubmit", json!({}));
    assert_eq!(fed.told(None).len(), 2);
    // An end of that turn, come after the next prompt, does not end the next.
    fed.hook(10, "UserPromptSubmit", json!({}));
    fed.late(5, 11, "Stop", json!({}));
    assert_eq!(fed.told(None)[2].2, None);
    assert_eq!(fed.told(None)[0], turn);
}

#[test]
fn a_prompt_that_comes_after_its_first_call_is_still_that_turns() {
    let mut fed = Fed::new();
    fed.late(2, 2, "PreToolUse", bash("a", "make"));
    assert_eq!(fed.told(None)[0], turn("- unprompted", 2, None));
    fed.late(1, 3, "UserPromptSubmit", json!({}));
    assert_eq!(fed.told(None), [turn("-", 1, None), span("Bash", 2, None)]);
    // The prompt come twice begins no second turn.
    fed.late(1, 4, "UserPromptSubmit", json!({}));
    assert_eq!(fed.told(None), [turn("-", 1, None), span("Bash", 2, None)]);
    // Two calls out of order are one turn's too.
    let mut fed = Fed::new();
    fed.late(4, 4, "PreToolUse", bash("b", "make"));
    fed.late(2, 5, "PreToolUse", bash("a", "make"));
    assert_eq!(fed.told(None)[0], turn("- unprompted", 2, None));
    assert_eq!(fed.told(None).len(), 3);
}

#[test]
fn a_prompt_ends_the_turn_whose_end_never_came() {
    let mut fed = Fed::new();
    fed.hook(0, "UserPromptSubmit", json!({}));
    fed.bash(1, "a", "make");
    fed.hook(5, "UserPromptSubmit", json!({}));
    assert_eq!(
        fed.told(None),
        [
            turn("-", 0, Some((5, Unfinished))),
            span("Bash", 1, Some((5, Unfinished))),
            turn("-", 5, None),
        ]
    );
}

#[test]
fn a_background_task_that_wakes_the_agent_begins_a_turn_no_prompt_did() {
    let mut fed = Fed::new();
    fed.hook(0, "UserPromptSubmit", json!({}));
    fed.hook(1, "Stop", json!({}));
    fed.bash(9, "a", "make");
    assert_eq!(fed.told(None)[1], turn("- unprompted", 9, None));
}

#[test]
fn an_interrupt_ends_the_turn_and_a_silence_only_until_it_speaks_again() {
    let mut fed = Fed::new();
    fed.hook(0, "UserPromptSubmit", json!({}));
    fed.bash(1, "a", "make");
    fed.spans.cut(None, Unfinished, WALL + 9000, fed.now(9));
    assert_eq!(fed.told(None)[0], turn("-", 0, Some((9, Unfinished))));
    assert_eq!(fed.told(None)[1], span("Bash", 1, Some((9, Unfinished))));
    // It was only silent: the call ends, the turn goes on.
    fed.done(12, "a");
    assert_eq!(fed.told(None)[1], span("Bash", 1, Some((12, Fine))));
    fed.bash(13, "b", "make");
    assert_eq!(fed.told(None)[0], turn("-", 0, None));
    fed.spans.cut(None, Unfinished, WALL + 20_000, fed.now(20));
    fed.hook(21, "Stop", json!({}));
    assert_eq!(fed.told(None)[0], turn("-", 0, Some((21, Fine))));
    // An event stamped as it ended is not late: it goes on without a prompt.
    fed.bash(21, "c", "make");
    assert_eq!(fed.told(None).last(), Some(&span("Bash", 21, None)));
    // Interrupted, it is over whatever comes.
    fed.hook(30, "UserPromptSubmit", json!({}));
    fed.spans.cut(None, Interrupted, WALL + 31_000, fed.now(31));
    fed.hook(32, "Stop", json!({}));
    let last = turn("-", 30, Some((31, Interrupted)));
    assert_eq!(fed.told(None).last(), Some(&last));
    // Nothing followed yet, nothing to end.
    let mut none = Fed::new();
    none.spans.cut(None, Interrupted, WALL, none.now(0));
    none.hook(1, "Stop", json!({}));
    assert_eq!(none.told(None), []);
}

#[test]
fn a_subagent_has_spans_of_its_own_with_its_name() {
    let mut fed = Fed::new();
    fed.hook(0, "UserPromptSubmit", json!({}));
    fed.hook(1, "SubagentStart", by("s", json!({})));
    fed.hook(2, "PreToolUse", by("s", bash("a", "make")));
    fed.hook(3, "Stop", json!({}));
    // The agent's end is not its own.
    assert_eq!(
        fed.told(Some("s")),
        [turn("Explore unprompted", 1, None), span("Bash", 2, None)]
    );
    fed.hook(4, "SubagentStop", by("s", json!({})));
    assert_eq!(
        fed.told(Some("s")),
        [
            turn("Explore unprompted", 1, Some((4, Fine))),
            span("Bash", 2, Some((4, Unfinished)))
        ]
    );
    assert_eq!(fed.told(None), [turn("-", 0, Some((3, Fine)))]);
    // A teammate works again, by its name, and leaves.
    let mate = by("s", json!({"teammate_name": "ana"}));
    fed.hook(5, "SubagentStart", mate.clone());
    fed.hook(6, "TeammateIdle", mate.clone());
    fed.hook(7, "SubagentStart", mate.clone());
    fed.hook(8, "SessionEnd", mate);
    assert_eq!(
        fed.told(Some("s"))[2..],
        [
            turn("ana unprompted", 5, Some((6, Fine))),
            turn("ana unprompted", 7, Some((8, Unfinished)))
        ]
    );
    // A subagent's event that names none is nobody's.
    fed.hook(9, "UserPromptSubmit", json!({}));
    for name in ["TeammateIdle", "SubagentStop", "SubagentStart"] {
        fed.hook(10, name, json!({"teammate_name": "ana"}));
    }
    assert_eq!(fed.told(None)[1..], [turn("-", 9, None)]);
    let mut fed = Fed::new();
    fed.hook(0, "SubagentStart", json!({"agent_type": "Explore"}));
    assert_eq!(fed.told(None), []);
    // An id too long is not kept.
    let long = "x".repeat(MAX_ID + 1);
    fed.hook(11, "PreToolUse", by(&long, bash("z", "make")));
    fed.hook(11, "PreToolUse", by(&long[1..], bash("z", "make")));
    assert_eq!(fed.told(Some(&long)), []);
    assert_eq!(fed.told(Some(&long[1..])).len(), 2);
}

#[test]
fn a_call_without_an_id_ends_with_the_last_open_one_of_its_tool() {
    let mut fed = Fed::new();
    let nameless = |tool: &str| json!({ "tool_name": tool });
    fed.hook(0, "PreToolUse", nameless("Bash"));
    fed.hook(1, "PreToolUse", nameless("Edit"));
    // A start too large to read has no id, its end has one.
    fed.done(2, "a");
    assert_eq!(fed.told(None)[1], span("Bash", 0, Some((2, Fine))));
    fed.hook(3, "PostToolUse", nameless("Edit"));
    assert_eq!(fed.told(None)[2], span("Edit", 1, Some((3, Fine))));
    fed.bash(4, "b", "make");
    // One with another id is not it.
    fed.done(5, "c");
    assert_eq!(fed.told(None)[3], span("Bash", 4, None));
    assert_eq!(fed.told(None)[4], span("Bash", 5, Some((5, Fine))));
    fed.hook(6, "PostToolUse", nameless("Bash"));
    assert_eq!(fed.told(None)[3], span("Bash", 4, Some((6, Fine))));
    // An id that is no plain one counts as none.
    fed.hook(7, "PreToolUse", bash("$(x)", "make"));
    let last = fed.spans.iter().next_back().and_then(Span::call);
    assert_eq!(last.unwrap().id, None);
    // Two without one are two calls.
    fed.hook(8, "PreToolUse", bash("$(x)", "make"));
    assert_eq!(fed.told(None).len(), 7);
}

#[test]
fn a_tools_name_is_cleaned_and_cut() {
    let mut fed = Fed::new();
    let tool = format!("\u{202E}{}", "t".repeat(100));
    let call = json!({ "tool_name": tool, "tool_use_id": "a" });
    fed.hook(0, "PreToolUse", call.clone());
    let kept = "t".repeat(MAX_NAME - 1) + "…";
    assert_eq!(fed.call("a").tool, kept);
    let mut nameless = call;
    nameless["tool_use_id"] = Value::Null;
    fed.hook(1, "PermissionRequest", nameless.clone());
    assert!(fed.call("a").asked);
    fed.hook(2, "PostToolUse", nameless);
    assert_eq!(fed.told(None)[1], span(&kept, 0, Some((2, Fine))));
    // No name, no call.
    fed.hook(3, "PreToolUse", json!({"tool_use_id": "b"}));
    assert_eq!(fed.told(None).len(), 2);
}

#[test]
fn a_permission_is_of_the_open_call_it_asks_for() {
    let mut fed = Fed::new();
    let ask = |command: &str| json!({"tool_name": "Bash", "tool_input": {"command": command}});
    fed.bash(0, "done", "one");
    fed.done(1, "done");
    fed.bash(2, "a", "one");
    fed.bash(2, "b", "two");
    fed.bash(2, "c", "three");
    fed.hook(3, "PermissionRequest", ask("one"));
    let asked = |fed: &Fed| ["done", "a", "b", "c"].map(|id| fed.call(id).asked);
    assert_eq!(asked(&fed), [false, true, false, false]);
    // With an input the start did not have, the last of its tool.
    fed.hook(4, "PermissionRequest", ask("changed"));
    assert_eq!(asked(&fed), [false, true, false, true]);
    // One that ended asks nothing more.
    fed.done(5, "a");
    fed.done(5, "c");
    let before = fed.call("c").permission;
    fed.bash(5, "d", "four");
    fed.done(5, "d");
    fed.hook(6, "PermissionRequest", ask("four"));
    assert!(!fed.call("d").asked);
    assert_eq!(fed.call("c").permission, before);
    assert!(fed.call("b").asked);
    fed.hook(5, "PermissionRequest", json!({"tool_name": "Edit"}));
    fed.hook(5, "PermissionRequest", by("s", ask("two")));
    assert_eq!(asked(&fed), [false, true, true, true]);
}

#[test]
fn a_permission_is_of_one_call_that_has_not_asked() {
    let mut fed = Fed::new();
    let edit = json!({"tool_name": "Edit", "tool_input": {"file_path": "/a"}});
    let make = json!({"tool_name": "Bash", "tool_input": {"command": "make"}});
    fed.bash(0, "a", "make");
    // Another tool's is not its own, though that one's start never came.
    fed.hook(1, "PermissionRequest", edit);
    assert!(!fed.call("a").asked);
    // Two of the same call ask one after the other: each is of its own.
    fed.bash(2, "b", "make");
    let asked = |fed: &Fed| ["a", "b"].map(|id| fed.call(id).permission.map(|at| at.sent_ns));
    fed.hook(3, "PermissionRequest", make.clone());
    fed.hook(4, "PermissionRequest", make);
    let at = |secs| Some(fed.at(secs, secs).sent_ns);
    assert_eq!(asked(&fed), [at(4), at(3)]);
}

/// The end of a Bash call that ran for `secs`.
fn ran(id: &str, secs: u64) -> Value {
    let mut end = bash(id, "");
    end["duration_ms"] = json!(secs * 1000);
    end
}

/// The dialogs shown at `secs`: a permission's, or none.
fn dialog(fed: &mut Fed, secs: u64, shown: bool) {
    let own = [(None, AgentState::WaitingPermission)];
    let now = fed.now(secs);
    let shown = if shown { &own[..] } else { &[] };
    fed.spans.waits(shown, WALL + secs * 1000, now);
}

/// The permission waits' `(start, end)`, in seconds.
fn permissions(fed: &Fed) -> Vec<(u64, Option<(u64, Outcome)>)> {
    let told = fed.told(None).into_iter();
    let waits = told.filter(|(what, ..)| what == "WaitingPermission");
    waits.map(|(_, start, end)| (start, end)).collect()
}

#[test]
fn a_permissions_wait_ends_when_its_call_began_to_run() {
    let ask = |command: &str| json!({"tool_name": "Bash", "tool_input": {"command": command}});
    let asking = || {
        let mut fed = Fed::new();
        fed.bash(1, "a", "make");
        fed.hook(1, "PermissionRequest", ask("make"));
        dialog(&mut fed, 1, true);
        fed
    };
    // One minute to approve it, thirteen to run.
    let mut fed = asking();
    assert_eq!(permissions(&fed), [(1, None)]);
    fed.hook(841, "PostToolUse", ran("a", 780));
    dialog(&mut fed, 841, false);
    assert_eq!(permissions(&fed), [(1, Some((61, Fine)))]);
    let calls = |fed: &Fed| -> Vec<_> { fed.spans.iter().filter_map(Span::ran).collect() };
    assert_eq!(calls(&fed), [fed.at(61, 61)]);
    // How long it ran not said: as long as it showed. So with a refusal, which has no end.
    let mut fed = asking();
    fed.done(841, "a");
    dialog(&mut fed, 841, false);
    assert_eq!(permissions(&fed), [(1, Some((841, Fine)))]);
    assert_eq!(calls(&fed), []);
    // It cannot have run before it asked.
    let mut fed = asking();
    fed.hook(9, "PostToolUse", ran("a", 100));
    assert_eq!(permissions(&fed), [(1, Some((1, Fine)))]);
    let mut fed = asking();
    fed.late(5, 7, "PostToolUse", ran("a", 4));
    assert_eq!(permissions(&fed), [(1, Some((1, Fine)))]);
    // The wait that had ended before it ran stays as it was.
    let mut fed = asking();
    fed.hook(5, "PreToolUse", bash("b", "ls"));
    dialog(&mut fed, 5, false);
    fed.late(7, 9, "PostToolUse", ran("a", 2));
    assert_eq!(permissions(&fed), [(1, Some((5, Fine)))]);
    // Another's call, and one that did not ask, are not in it.
    let mut fed = asking();
    fed.hook(2, "PreToolUse", by("s", bash("s", "make")));
    fed.hook(2, "PermissionRequest", by("s", ask("make")));
    fed.hook(3, "PostToolUse", by("s", ran("s", 1)));
    fed.bash(3, "b", "ls");
    fed.hook(4, "PostToolUse", ran("b", 1));
    assert_eq!(permissions(&fed), [(1, None)]);
    fed.hook(9, "PostToolUse", ran("a", 5));
    assert_eq!(permissions(&fed), [(1, Some((4, Fine)))]);
}

#[test]
fn a_wait_for_several_permissions_ends_with_the_last_one_given() {
    let ask = |command: &str| json!({"tool_name": "Bash", "tool_input": {"command": command}});
    let two = |then: u64| {
        let mut fed = Fed::new();
        fed.bash(1, "a", "make");
        fed.bash(1, "b", "test");
        fed.hook(1, "PermissionRequest", ask("make"));
        dialog(&mut fed, 1, true);
        fed.hook(then, "PermissionRequest", ask("test"));
        dialog(&mut fed, then, true);
        fed
    };
    // Whichever ends first.
    let mut fed = two(2);
    fed.hook(20, "PostToolUse", ran("b", 10));
    assert_eq!(permissions(&fed), [(1, None)]);
    fed.hook(30, "PostToolUse", ran("a", 26));
    assert_eq!(permissions(&fed), [(1, Some((10, Fine)))]);
    let mut fed = two(2);
    fed.hook(20, "PostToolUse", ran("a", 16));
    assert_eq!(permissions(&fed), [(1, None)]);
    fed.hook(30, "PostToolUse", ran("b", 20));
    assert_eq!(permissions(&fed), [(1, Some((10, Fine)))]);
    // A dialog that opened as the other left is another wait: its call holds nothing back.
    let mut fed = Fed::new();
    fed.bash(1, "a", "make");
    fed.hook(1, "PermissionRequest", ask("make"));
    dialog(&mut fed, 1, true);
    fed.bash(5, "b", "test");
    dialog(&mut fed, 5, false);
    fed.hook(5, "PermissionRequest", ask("test"));
    dialog(&mut fed, 5, true);
    fed.hook(9, "PostToolUse", ran("a", 6));
    assert_eq!(permissions(&fed), [(1, Some((3, Fine))), (5, None)]);
    fed.hook(9, "PostToolUse", ran("b", 1));
    assert_eq!(permissions(&fed)[1], (5, Some((8, Fine))));
}

#[test]
fn a_compaction_is_a_span_in_any_order() {
    let mut fed = Fed::new();
    fed.hook(0, "PreCompact", json!({}));
    fed.hook(1, "PreCompact", json!({}));
    assert_eq!(fed.told(None), [span("compaction", 0, None)]);
    fed.hook(3, "PostCompact", json!({}));
    let first = span("compaction", 0, Some((3, Fine)));
    assert_eq!(fed.told(None), std::slice::from_ref(&first));
    // The next one's end comes first.
    fed.hook(9, "PostCompact", json!({}));
    fed.late(6, 10, "PreCompact", json!({}));
    let second = span("compaction", 6, Some((9, Fine)));
    assert_eq!(fed.told(None), [first, second]);
    // One stamped as the last one ended is the next.
    fed.hook(9, "PreCompact", json!({}));
    assert_eq!(fed.told(None)[2], span("compaction", 9, None));
}

#[test]
fn a_wait_lasts_as_long_as_its_dialog() {
    use AgentState::{WaitingAnswer, WaitingPermission};
    let mut fed = Fed::new();
    fed.hook(0, "UserPromptSubmit", json!({}));
    let own = (None, WaitingPermission);
    let sub = (Some("s"), WaitingAnswer);
    let waits = |fed: &mut Fed, secs: u64, dialogs: &[(Option<&str>, AgentState)]| {
        let now = fed.now(secs);
        fed.spans.waits(dialogs, WALL + secs * 1000, now);
    };
    waits(&mut fed, 1, &[own]);
    waits(&mut fed, 2, &[own, sub]);
    waits(&mut fed, 5, &[sub]);
    waits(&mut fed, 6, &[(Some("s"), WaitingPermission)]);
    waits(&mut fed, 7, &[]);
    let permission = |start, end| span("WaitingPermission", start, Some((end, Fine)));
    assert_eq!(fed.told(None)[1..], [permission(1, 5)]);
    let answer = span("WaitingAnswer", 2, Some((6, Fine)));
    assert_eq!(fed.told(Some("s")), [answer, permission(6, 7)]);
    // Ordered after the last hook that came.
    let last = fed.spans.iter().last().unwrap();
    assert_eq!(last.start.sent_ns, SENT);
}

#[test]
fn the_oldest_span_that_ended_goes_past_the_bound() {
    let mut fed = Fed::new();
    fed.hook(0, "UserPromptSubmit", json!({}));
    fed.bash(0, "open", "make");
    for n in 0..SPANS as u64 {
        let id = n.to_string();
        fed.bash(n, &id, "ls");
        fed.done(n, &id);
    }
    assert_eq!(fed.spans.iter().count(), SPANS);
    // What went is told: calls, no turn of the agent's own.
    let lost = |turns, secs: u64| Lost {
        turns,
        sent_ns: Some(SENT + secs * 1_000_000_000),
    };
    assert_eq!(fed.spans.lost(), lost(false, 1));
    let kept: Vec<_> = fed.spans.iter().filter_map(Span::call).collect();
    assert_eq!(kept[0].id.as_deref(), Some("open"));
    assert_eq!(kept[1].id.as_deref(), Some("2"));
    assert!(fed.spans.iter().next().unwrap().turn());
    // With none ended, the oldest call; the turn stays.
    let mut fed = Fed::new();
    for n in 0..SPANS as u64 {
        fed.bash(n, &n.to_string(), "ls");
    }
    assert!(fed.spans.iter().next().unwrap().turn());
    let second = fed.spans.iter().nth(1).unwrap().call().unwrap();
    assert_eq!(second.id.as_deref(), Some("1"));
    assert_eq!(fed.spans.iter().count(), SPANS);
    // Turns alone, the oldest.
    let mut fed = Fed::new();
    for n in 0..=SPANS as u64 {
        fed.hook(n, "SubagentStart", by(&n.to_string(), json!({})));
    }
    assert_eq!(fed.spans.iter().next().unwrap().who.as_deref(), Some("1"));
    assert_eq!(fed.spans.iter().count(), SPANS);
    assert_eq!(fed.spans.lost(), lost(false, 0));
    // A turn that ended stays until the last thing in it that ended is gone.
    let mut fed = Fed::new();
    fed.hook(0, "UserPromptSubmit", json!({}));
    for id in ["a", "b"] {
        fed.bash(1, id, "ls");
        fed.done(1, id);
    }
    fed.hook(2, "Stop", json!({}));
    fed.hook(3, "UserPromptSubmit", json!({}));
    for n in 0..SPANS as u64 - 4 {
        fed.bash(4, &n.to_string(), "ls");
        fed.done(4, &n.to_string());
    }
    let mut kept = Vec::new();
    for n in 5..9 {
        kept.push(
            (fed.told(None)[..3])
                .iter()
                .map(|told| told.1)
                .collect::<Vec<_>>(),
        );
        fed.bash(n, &format!("new {n}"), "ls");
    }
    assert_eq!(
        kept,
        [vec![0, 1, 1], vec![0, 1, 3], vec![0, 3, 4], vec![3, 4, 4]]
    );
    // The agent's own, and a span's number is never given again.
    let mut fed = Fed::new();
    assert_eq!(fed.spans.lost(), Lost::default());
    for n in 0..=SPANS as u64 {
        fed.hook(n, "UserPromptSubmit", json!({}));
    }
    assert_eq!(fed.spans.lost(), lost(true, 0));
    let numbers: Vec<u64> = fed.spans.iter().map(|span| span.n).collect();
    assert!(numbers.iter().copied().eq(2..=SPANS as u64 + 1));
}

#[test]
fn the_quietest_records_past_the_bound_are_emptied() {
    let mut records: Vec<Fed> = (0..RECORDS as u64 + 2).map(|_| Fed::new()).collect();
    let start = records[0].start;
    for (n, fed) in records.iter_mut().enumerate() {
        fed.start = start;
        // The first two are the last to speak.
        let secs = if n < 2 { 1000 } else { n as u64 };
        fed.hook(secs, "UserPromptSubmit", json!({}));
    }
    // The third, quiet too, has a call open: it is spared.
    records[2].bash(3, "a", "make");
    // One with nothing is not counted.
    records.push(Fed::new());
    trim(records.iter_mut().map(|fed| &mut fed.spans));
    let empty = |fed: &Fed| fed.spans.iter().next().is_none();
    let emptied: Vec<usize> = (0..records.len()).filter(|&n| empty(&records[n])).collect();
    assert_eq!(emptied, [3, 4, RECORDS + 2]);
    let lost = Lost {
        turns: true,
        sent_ns: Some(SENT + 3_000_000_000),
    };
    assert_eq!(records[3].spans.lost(), lost);
    assert_eq!(records[0].spans.lost(), Lost::default());
    // Their memory is given back.
    assert_eq!(records[3].spans.spans.capacity(), 0);
    trim(records.iter_mut().map(|fed| &mut fed.spans));
    assert_eq!(records.iter().filter(|fed| empty(fed)).count(), 3);
}

fn repeating(times: u32) -> Option<Stuck> {
    let tool = "Bash".into();
    let secs = 180;
    Some(Stuck::Repeating { tool, times, secs })
}

#[test]
fn the_same_call_five_times_in_three_minutes_is_repeating() {
    let mut fed = Fed::new();
    fed.hook(0, "UserPromptSubmit", json!({}));
    for n in 0..4 {
        let id = format!("a{n}");
        fed.bash(
            n * 10,
            &id,
            ["make", " make ", "make\n", "\tmake"][n as usize],
        );
        fed.done(n * 10 + 1, &id);
        // Others between them do not count, nor do they break it.
        fed.bash(n * 10 + 2, &format!("b{n}"), "make test");
        fed.bash(n * 10 + 3, &format!("c{n}"), "ls");
    }
    fed.bash(40, "c4", "ls");
    assert_eq!(fed.stuck(40), None);
    fed.bash(41, "a4", "make");
    assert_eq!(fed.stuck(41), repeating(5));
    fed.bash(50, "a5", "make");
    assert_eq!(fed.stuck(50), repeating(6));
    // The first is out of the window at 180 s, the second at 190 s: it clears by itself.
    assert_eq!(fed.stuck(179), repeating(6));
    assert_eq!(fed.stuck(180), repeating(5));
    assert_eq!(fed.stuck(189), repeating(5));
    assert_eq!(fed.stuck(190), None);
}

#[test]
fn the_most_repeated_call_is_the_one_told() {
    let mut fed = Fed::new();
    let edit = json!({"tool_name": "Edit", "tool_input": {"file_path": "/a", "old_string": "x"}});
    for n in 0..6 {
        fed.hook(n, "PreToolUse", edit.clone());
        if n > 0 {
            fed.bash(n, &n.to_string(), "make");
        }
    }
    let tool = "Edit".into();
    let (times, secs) = (6, 180);
    let edits = Stuck::Repeating { tool, times, secs };
    assert_eq!(fed.stuck(6), Some(edits));
    // Of two repeated as often, the one whose calls are the newer.
    fed.bash(7, "7", "make");
    assert_eq!(fed.stuck(7), repeating(6));
}

#[test]
fn an_edit_that_worked_between_two_runs_of_a_command_is_ordinary_work() {
    let edit = |id: &str, text: &str| {
        let input = json!({"file_path": "/a", "new_string": text});
        json!({"tool_name": "Edit", "tool_use_id": id, "tool_input": input})
    };
    let runs = |fed: &mut Fed, from: u64, times: u64| {
        for n in from..from + times {
            fed.bash(n, &n.to_string(), "make test");
            fed.done(n, &n.to_string());
        }
    };
    let mut fed = Fed::new();
    for n in 0..6 {
        fed.hook(n * 10, "PreToolUse", edit(&format!("e{n}"), &n.to_string()));
        fed.hook(n * 10 + 1, "PostToolUse", edit(&format!("e{n}"), ""));
        runs(&mut fed, n * 10 + 2, 1);
    }
    assert_eq!(fed.stuck(60), None);
    // Since the last edit: four more make five.
    runs(&mut fed, 60, 3);
    assert_eq!(fed.stuck(63), None);
    runs(&mut fed, 63, 1);
    assert_eq!(fed.stuck(64), repeating(5));
    // One that failed changed nothing.
    fed.hook(65, "PreToolUse", edit("no", "x"));
    assert_eq!(fed.stuck(65), repeating(5));
    fed.hook(66, "PostToolUseFailure", edit("no", "x"));
    assert_eq!(fed.stuck(66), repeating(5));
    // Nor does a subagent's.
    fed.hook(67, "PreToolUse", by("s", edit("s", "x")));
    fed.hook(67, "PostToolUse", by("s", edit("s", "x")));
    assert_eq!(fed.stuck(67), repeating(5));
    fed.hook(62, "PreToolUse", edit("yes", "y"));
    fed.hook(62, "PostToolUse", edit("yes", "y"));
    assert_eq!(fed.stuck(67), None);
    // The runs stamped as it ended are not after it.
    let mut fed = Fed::new();
    fed.hook(1, "PreToolUse", edit("e", "x"));
    fed.hook(2, "PostToolUse", edit("e", "x"));
    for id in ["a", "b", "c", "d", "e2"] {
        fed.bash(2, id, "make test");
    }
    assert_eq!(fed.stuck(3), None);
    // The same edit again and again is one, however well it goes.
    let mut fed = Fed::new();
    for n in 0..5 {
        let id = n.to_string();
        fed.hook(n, "PreToolUse", edit(&id, "same"));
        fed.hook(n, "PostToolUse", edit(&id, "same"));
    }
    let (tool, times, secs) = ("Edit".into(), 5, 180);
    assert_eq!(fed.stuck(5), Some(Stuck::Repeating { tool, times, secs }));
}

#[test]
fn calls_too_large_to_forward_never_repeat() {
    let mut fed = Fed::new();
    for n in 0..6 {
        let call = json!({"hive_error": "too large", "tool_name": "Write"});
        fed.hook(n, "PreToolUse", call.clone());
        fed.hook(n, "PostToolUse", call);
    }
    assert_eq!(fed.stuck(6), None);
}

#[test]
fn only_the_calls_of_the_turn_under_way_repeat() {
    let mut fed = Fed::new();
    let four = |fed: &mut Fed, from: u64| {
        for n in from..from + 4 {
            fed.bash(n, &n.to_string(), "make");
        }
    };
    fed.hook(0, "UserPromptSubmit", json!({}));
    four(&mut fed, 1);
    fed.hook(9, "Stop", json!({}));
    // The user asking for it again is no loop.
    fed.hook(10, "UserPromptSubmit", json!({}));
    four(&mut fed, 11);
    assert_eq!(fed.stuck(15), None);
    fed.bash(16, "last", "make");
    assert_eq!(fed.stuck(16), repeating(5));
    fed.hook(17, "Stop", json!({}));
    assert_eq!(fed.stuck(17), None);
}

#[test]
fn a_subagents_calls_are_its_own() {
    let mut fed = Fed::new();
    for n in 0..4 {
        fed.bash(n, &format!("a{n}"), "make");
        fed.hook(n, "PreToolUse", by("s", bash(&format!("s{n}"), "make")));
        fed.hook(n, "PreToolUse", by("t", bash(&format!("t{n}"), "make")));
    }
    fed.hook(5, "PreToolUse", by("s", bash("s5", "make")));
    let now = fed.now(6);
    assert_eq!(fed.stuck(6), None);
    assert_eq!(fed.spans.stuck(Some("s"), LONG, now), repeating(5));
    assert_eq!(fed.spans.stuck(Some("t"), LONG, now), None);
    assert_eq!(fed.spans.stuck(Some("nobody"), LONG, now), None);
}

fn long(tool: &str, since: u64) -> Option<Stuck> {
    let tool = tool.into();
    let since_ms = WALL + since * 1000;
    Some(Stuck::Long { tool, since_ms })
}

const MINS_20: u64 = 20 * 60;

#[test]
fn a_call_still_running_past_the_set_time_is_long() {
    let mut fed = Fed::new();
    fed.hook(0, "UserPromptSubmit", json!({}));
    assert_eq!(fed.stuck(10 * MINS_20), None, "nothing runs");
    fed.bash(5, "a", "make");
    assert_eq!(fed.stuck(4 + MINS_20), None);
    assert_eq!(fed.stuck(5 + MINS_20), long("Bash", 5));
    assert_eq!(fed.stuck(5 + 9 * MINS_20), long("Bash", 5));
    fed.done(2000, "a");
    assert_eq!(fed.stuck(2000), None);
    assert_eq!(fed.stuck(2000 + MINS_20), None);
    // One that never ends goes with its turn.
    fed.bash(3000, "b", "make");
    assert_eq!(fed.stuck(3000 + MINS_20), long("Bash", 3000));
    fed.hook(3000 + MINS_20, "Stop", json!({}));
    assert_eq!(fed.stuck(3000 + MINS_20), None);
}

#[test]
fn a_refused_call_left_open_is_not_long_while_the_agent_goes_on() {
    let mut fed = Fed::new();
    fed.bash(0, "refused", "make");
    fed.bash(600, "b", "ls");
    fed.done(700, "b");
    assert_eq!(fed.stuck(MINS_20), None);
    assert_eq!(fed.stuck(600 + MINS_20), None);
    assert_eq!(fed.stuck(699 + MINS_20), None);
    // Nothing since: it may be that one, still running.
    assert_eq!(fed.stuck(700 + MINS_20), long("Bash", 0));
    // The last one begun is the one told.
    fed.bash(800, "c", "make");
    assert_eq!(fed.stuck(700 + MINS_20), None);
    assert_eq!(fed.stuck(800 + MINS_20), long("Bash", 800));
}

#[test]
fn a_wait_is_never_a_long_command() {
    for tool in ["Agent", "AskUserQuestion", "TaskOutput"] {
        let mut fed = Fed::new();
        fed.hook(0, "PreToolUse", json!({ "tool_name": tool }));
        assert_eq!(fed.stuck(2 * MINS_20), None, "{tool}");
    }
    // A quiet subagent is what goes on, not the command refused beside it.
    let mut fed = Fed::new();
    fed.hook(
        0,
        "PreToolUse",
        json!({"tool_name": "Agent", "tool_use_id": "s"}),
    );
    fed.bash(1, "refused", "make");
    assert_eq!(fed.stuck(2 * MINS_20), None);
    let gone = json!({"tool_name": "Agent", "tool_use_id": "s"});
    fed.hook(2, "PostToolUse", gone);
    assert_eq!(fed.stuck(2 * MINS_20), long("Bash", 1));
    // Nothing says when a permission was given, so when the command began to run.
    let mut fed = Fed::new();
    fed.bash(0, "a", "make");
    fed.hook(1, "PermissionRequest", bash("", "make"));
    assert_eq!(fed.stuck(2 * MINS_20), None);
    // Sent to the background, it ended at once.
    let mut fed = Fed::new();
    fed.bash(0, "a", "make");
    fed.done(1, "a");
    assert_eq!(fed.stuck(2 * MINS_20), None);
    // An MCP server's form waits for the user; the other calls go on.
    let mut fed = Fed::new();
    let mcp = json!({"tool_name": "mcp__db__query", "tool_use_id": "m"});
    fed.hook(0, "PreToolUse", mcp);
    assert_eq!(fed.stuck(MINS_20), long("mcp__db__query", 0));
    fed.hook(1, "Elicitation", json!({"message": "Name?"}));
    assert_eq!(fed.stuck(2 * MINS_20), None);
    fed.bash(2, "a", "make");
    fed.hook(3, "Elicitation", json!({"message": "Name?"}));
    assert_eq!(fed.stuck(2 * MINS_20), long("Bash", 2));
}

#[test]
fn a_duration_is_a_number_that_can_be() {
    let of = |ms: Value| duration(&json!({ "duration_ms": ms }));
    assert_eq!(of(json!(0)), Some(0));
    // A week.
    assert_eq!(MAX_DURATION_MS, 604_800_000);
    assert_eq!(of(json!(MAX_DURATION_MS)), Some(MAX_DURATION_MS));
    for odd in [
        json!(MAX_DURATION_MS + 1),
        json!(-1),
        json!("1"),
        json!(null),
    ] {
        assert_eq!(of(odd.clone()), None, "{odd}");
    }
    assert_eq!(duration(&json!("text")), None);
    // Before the machine started: the start is the end's, never a panic.
    let at = At {
        sent_ns: 5,
        ms: 5,
        now: Instant::now(),
    };
    let before = at.before(u64::MAX);
    assert_eq!((before.sent_ns, before.ms), (0, 0));
    assert!(before.now <= at.now);
}

#[test]
fn a_call_began_once_its_start_was_seen_and_not_for_its_end_alone() {
    let mut fed = Fed::new();
    let began = |fed: &Fed, who, id: &str| fed.spans.began(who, &bash(id, ""));
    fed.bash(1, "a", "make");
    assert!(began(&fed, None, "a") && !began(&fed, None, "b"));
    // Another's call is not its own.
    assert!(!began(&fed, Some("x"), "a"));
    fed.done(2, "a");
    fed.done(3, "b");
    assert!(began(&fed, None, "a") && !began(&fed, None, "b"));
    // Its start comes late.
    fed.late(1, 4, "PreToolUse", bash("b", "make"));
    assert!(began(&fed, None, "b"));
    // Without an id nothing says which call it is.
    let mut unnamed = bash("c", "make");
    unnamed.as_object_mut().unwrap().remove("tool_use_id");
    fed.hook(5, "PreToolUse", unnamed.clone());
    assert!(!fed.spans.began(None, &unnamed));
}

use std::time::{Duration, Instant};

use hive_protocol::{AgentState, Control, Frame, MAX_PAYLOAD};
use serde_json::{Value, json};

use super::*;
use crate::adapter::{Adapter, ClaudeCode};
use crate::spans::{At, SPANS};

/// The turn's start on the wall clock and the hooks': far apart, so that mixing them shows.
const WALL: u64 = 1_700_000_000_000;
const SENT: u64 = 5_000_000_000;

/// A record fed by hook events, each at a millisecond of its own.
struct Fed {
    spans: Spans,
    start: Instant,
}

impl Fed {
    fn new() -> Self {
        Self {
            spans: Spans::default(),
            start: Instant::now(),
        }
    }

    /// A prompt at 0.
    fn asked() -> Self {
        let mut fed = Self::new();
        fed.hook(0, "UserPromptSubmit", json!({}));
        fed
    }

    fn now(&self, ms: u64) -> Instant {
        self.start + Duration::from_millis(ms)
    }

    /// One hook, sent and received at `ms`.
    fn hook(&mut self, ms: u64, name: &str, payload: Value) {
        let event = ClaudeCode.translate(name, None, payload);
        let at = At {
            sent_ns: SENT + ms * 1_000_000,
            ms: WALL + ms,
            now: self.now(ms),
        };
        self.spans.follow(&event, at);
    }

    fn begin(&mut self, ms: u64, tool: &str, id: &str) {
        self.hook(ms, "PreToolUse", call(tool, id));
    }

    fn done(&mut self, ms: u64, tool: &str, id: &str) {
        self.hook(ms, "PostToolUse", call(tool, id));
    }

    /// The end of a call that ran `ran` ms.
    fn ran(&mut self, ms: u64, tool: &str, id: &str, ran: u64) {
        let mut done = call(tool, id);
        done["duration_ms"] = json!(ran);
        self.hook(ms, "PostToolUse", done);
    }

    fn dialogs(&mut self, ms: u64, open: &[(Option<&str>, AgentState)]) {
        let now = self.now(ms);
        self.spans.waits(open, WALL + ms, now);
    }

    fn at(&self, ms: u64) -> Timeline {
        timeline(&self.spans, None, WALL + ms)
    }

    /// The newest turn's lanes at `ms`, as they read.
    fn lanes(&self, ms: u64) -> Vec<String> {
        self.at(ms).shown.unwrap().lanes.iter().map(read).collect()
    }
}

/// A lane as text: `Bash 5+ of 2: 0-3 ok, 4-~ running`, `+` for a total that grows, `~` for a
/// length that is not known.
fn read(lane: &Lane) -> String {
    let name = lane.name.clone();
    let name = name.unwrap_or_else(|| format!("{:?}", lane.kind).to_lowercase());
    let guess = |unsure| if unsure { "~" } else { "" };
    let grows = if lane.total.running { "+" } else { "" };
    let grows = format!("{grows}{}", guess(lane.total.unsure));
    let bars = lane.bars.iter().map(|bar| {
        let end = bar.end.map_or(String::new(), |end| end.to_string());
        let how = format!("{:?}", bar.how).to_lowercase();
        let by = bar.by.as_ref().map_or(String::new(), |by| format!(" {by}"));
        format!("{}-{end}{} {how}{by}", bar.start, guess(bar.unsure))
    });
    let bars: Vec<_> = bars.collect();
    let (ms, calls) = (lane.total.ms, lane.calls);
    format!("{name} {ms}{grows} of {calls}: {}", bars.join(", "))
}

fn call(tool: &str, id: &str) -> Value {
    json!({"tool_name": tool, "tool_use_id": id, "tool_input": {"command": "MARKER"}})
}

/// `payload` as a hook of the subagent `id`, an Explore.
fn by(id: &str, mut payload: Value) -> Value {
    payload["agent_id"] = json!(id);
    payload["agent_type"] = json!("Explore");
    payload
}

const PERMISSION: AgentState = AgentState::WaitingPermission;

#[test]
fn an_agent_with_no_turn_has_an_empty_timeline() {
    let empty = Timeline {
        at_ms: WALL,
        turns: Vec::new(),
        earlier: false,
        shown: None,
    };
    assert_eq!(Fed::new().at(0), empty);
}

#[test]
fn a_turn_has_a_lane_for_each_tool_in_the_order_they_came() {
    let mut fed = Fed::asked();
    fed.begin(10, "Bash", "a");
    fed.done(30, "Bash", "a");
    fed.begin(40, "Edit", "b");
    fed.done(45, "Edit", "b");
    fed.begin(50, "Bash", "c");
    fed.hook(60, "PostToolUseFailure", call("Bash", "c"));
    fed.hook(70, "PreCompact", json!({}));
    fed.hook(90, "PostCompact", json!({}));
    fed.begin(95, "Bash", "d");
    let running = [
        "Bash 35+ of 3: 10-30 ok, 50-60 failed, 95- running",
        "Edit 5 of 1: 40-45 ok",
        "compaction 20 of 0: 70-90 ok",
    ];
    assert_eq!(fed.lanes(100), running);
    let told = fed.at(100);
    let turn = |n, start_ms, ms, how, prompted, calls| TimelineTurn {
        n,
        start_ms,
        ms,
        how,
        prompted,
        calls,
    };
    let first = turn(1, WALL, 100, BarState::Running, true, 4);
    assert_eq!(told.turns, [first]);
    let shown = told.shown.unwrap();
    assert_eq!((shown.n, shown.ms, shown.partial), (1, 100, false));
    // It ends, and a background task begins another: the newest first, and shown.
    fed.done(110, "Bash", "d");
    fed.hook(120, "Stop", json!({}));
    fed.begin(200, "Read", "e");
    let told = fed.at(230);
    let first = turn(1, WALL, 120, BarState::Ok, true, 4);
    let woken = turn(7, WALL + 200, 30, BarState::Running, false, 1);
    assert_eq!(told.turns, [woken, first]);
    assert_eq!(fed.lanes(230), ["Read 30+ of 1: 0- running"]);
    // The first, by its number; one never known shows nothing.
    let of = |n| timeline(&fed.spans, Some(n), WALL + 230).shown;
    let shown = of(1).unwrap();
    assert_eq!((shown.n, shown.ms, shown.lanes.len()), (1, 120, 3));
    assert_eq!(of(2), None);
}

/// Its hook may be delivered twice, before its first call or after.
#[test]
fn a_prompt_that_comes_twice_is_one_turn() {
    let mut fed = Fed::asked();
    fed.hook(0, "UserPromptSubmit", json!({}));
    fed.begin(10, "Bash", "a");
    fed.hook(0, "UserPromptSubmit", json!({}));
    fed.done(30, "Bash", "a");
    let turns = fed.at(40).turns;
    let turns: Vec<_> = turns.iter().map(|t| (t.n, t.prompted, t.calls)).collect();
    assert_eq!(turns, [(1, true, 1)]);
    assert_eq!(fed.lanes(40), ["Bash 20 of 1: 10-30 ok"]);
}

#[test]
fn calls_at_the_same_time_count_once() {
    let mut fed = Fed::asked();
    for (at, id) in [(10, "a"), (12, "b"), (20, "c")] {
        fed.begin(at, "Read", id);
    }
    for (at, id) in [(18, "b"), (30, "a"), (40, "c")] {
        fed.done(at, "Read", id);
    }
    fed.begin(50, "Read", "d");
    fed.done(55, "Read", "d");
    let read = "Read 35 of 4: 10-30 ok, 12-18 ok, 20-40 ok, 50-55 ok";
    assert_eq!(fed.lanes(60), [read]);
}

#[test]
fn a_call_that_waited_for_you_counts_only_while_it_ran() {
    let mut fed = Fed::asked();
    fed.begin(10, "Bash", "a");
    fed.hook(11, "PermissionRequest", call("Bash", "a"));
    fed.dialogs(11, &[(None, PERMISSION)]);
    // Open: it has not run yet, and only the wait grows.
    let asking = [
        "Bash 0 of 1: 10-10 asking",
        "permission 39+~ of 0: 11-~ running",
    ];
    assert_eq!(fed.lanes(50), asking);
    let waited = |fed: &Fed, ms| fed.at(ms).shown.unwrap().waited;
    let total = |ms, running, unsure| Total {
        ms,
        running,
        unsure,
    };
    assert_eq!(waited(&fed, 50), total(39, true, true));
    // Its end says how long it ran: before that, it waited.
    let mut told = Fed::asked();
    told.begin(10, "Bash", "a");
    told.hook(11, "PermissionRequest", call("Bash", "a"));
    told.dialogs(11, &[(None, PERMISSION)]);
    told.ran(100, "Bash", "a", 40);
    told.dialogs(100, &[]);
    let ran = ["Bash 40 of 1: 60-100 ok", "permission 49 of 0: 11-60 ok"];
    assert_eq!(told.lanes(100), ran);
    assert_eq!(waited(&told, 100), total(49, false, false));
    // Else it may have run all along, or not at all: it has no time but its end's.
    fed.done(100, "Bash", "a");
    fed.dialogs(100, &[]);
    let either = [
        "Bash 0~ of 1: 100-100~ ok",
        "permission 89~ of 0: 11-100~ ok",
    ];
    assert_eq!(fed.lanes(120), either);
    assert_eq!(waited(&fed, 120), total(89, false, true));
    // Nor when it was cut: its run is in the wait, and in no other total.
    let mut cut = Fed::asked();
    cut.begin(10, "Bash", "a");
    cut.hook(11, "PermissionRequest", call("Bash", "a"));
    cut.dialogs(11, &[(None, PERMISSION)]);
    cut.hook(90, "Stop", json!({}));
    let cut_short = [
        "Bash 0 of 1: 10-90 unfinished",
        "permission 79~ of 0: 11-90~ interrupted",
    ];
    assert_eq!(cut.lanes(120), cut_short);
    // Asked again after a first dialog closed: it waits, for the second now.
    let mut twice = Fed::asked();
    twice.begin(10, "Bash", "a");
    twice.hook(11, "PermissionRequest", call("Bash", "a"));
    twice.dialogs(11, &[(None, PERMISSION)]);
    twice.dialogs(20, &[]);
    twice.dialogs(30, &[(None, PERMISSION)]);
    assert_eq!(twice.lanes(50)[0], "Bash 0 of 1: 10-10 asking");
    // A dialog open to its very end, or past it, leaves it no time.
    for closed in [100, 130] {
        let mut fed = Fed::asked();
        fed.begin(10, "Bash", "a");
        fed.hook(11, "PermissionRequest", call("Bash", "a"));
        fed.dialogs(11, &[(None, PERMISSION)]);
        fed.done(100, "Bash", "a");
        assert_eq!(fed.lanes(120)[0], "Bash 0~ of 1: 100-100~ ok");
        fed.dialogs(closed, &[]);
        assert_eq!(fed.lanes(140)[0], "Bash 0~ of 1: 100-100~ ok");
    }
}

#[test]
fn a_wait_is_known_once_each_of_its_own_calls_said_how_long_it_ran() {
    let mut fed = Fed::asked();
    fed.hook(1, "SubagentStart", by("x", json!({})));
    fed.begin(10, "Bash", "a");
    fed.hook(11, "PermissionRequest", call("Bash", "a"));
    fed.hook(11, "PreToolUse", by("x", call("Bash", "b")));
    fed.hook(11, "PermissionRequest", by("x", call("Bash", "b")));
    fed.dialogs(11, &[(None, PERMISSION), (Some("x"), PERMISSION)]);
    let waits = |fed: &Fed| fed.lanes(200).swap_remove(2);
    let both = "permission 189+~ of 0: 11-~ running, 11-~ running Explore";
    assert_eq!(waits(&fed), both);
    fed.ran(100, "Bash", "a", 40);
    let one = "permission 189+~ of 0: 11-60 ok, 11-~ running Explore";
    assert_eq!(waits(&fed), one);
    // Given at once: nobody waited.
    let mut fed = Fed::asked();
    fed.begin(10, "Bash", "a");
    fed.hook(11, "PermissionRequest", call("Bash", "a"));
    fed.dialogs(11, &[(None, PERMISSION)]);
    fed.ran(31, "Bash", "a", 20);
    let lanes = ["Bash 20 of 1: 11-31 ok", "permission 0 of 0: 11-11 ok"];
    assert_eq!(fed.lanes(40), lanes);
}

/// The bars of the permissions' lane at `ms`, and what the turn says it waited.
fn waits(fed: &Fed, ms: u64) -> (String, u64) {
    let shown = fed.at(ms).shown.unwrap();
    let mut lanes = shown.lanes.iter();
    let lane = lanes.find(|lane| lane.kind == LaneKind::Permission);
    (read(lane.unwrap()), shown.waited.ms)
}

/// The agent's calls "a", which asks at 11, and "b", whose hook at 12 closes that dialog in the
/// record while it is still on the screen.
fn beside() -> Fed {
    let mut fed = Fed::asked();
    fed.begin(10, "Bash", "a");
    fed.hook(11, "PermissionRequest", call("Bash", "a"));
    fed.dialogs(11, &[(None, PERMISSION)]);
    fed.begin(12, "Read", "b");
    fed.dialogs(12, &[]);
    fed
}

#[test]
fn another_call_beside_a_dialog_does_not_end_the_wait() {
    // Nothing tells whether it was answered: no length, and the command is not known to run.
    let mut fed = beside();
    let open = "permission 0 of 0: 11- unfinished".to_owned();
    assert_eq!(waits(&fed, 600), (open, 0));
    assert_eq!(fed.lanes(600)[0], "Bash 0 of 1: 10-10 asking");
    // Its end says how long it ran, so when it was answered.
    fed.ran(700, "Bash", "a", 40);
    let known = "permission 649 of 0: 11-660 ok".to_owned();
    assert_eq!(waits(&fed, 800), (known.clone(), 649));
    assert_eq!(fed.lanes(800)[0], "Bash 40 of 1: 660-700 ok");
    // The same when the other came after the answer.
    let mut after = Fed::asked();
    after.begin(10, "Bash", "a");
    after.hook(11, "PermissionRequest", call("Bash", "a"));
    after.dialogs(11, &[(None, PERMISSION)]);
    after.begin(680, "Read", "b");
    after.dialogs(680, &[]);
    after.ran(700, "Bash", "a", 40);
    assert_eq!(waits(&after, 800), (known, 649));
}

#[test]
fn the_late_reminder_of_a_permission_is_no_wait_of_its_own() {
    // As the agent follows them: the reminder is a dialog again once "b" had closed the first.
    let start = Instant::now();
    let mut agent = crate::states::Agent::new(1, start, 0);
    let mut hook = |ms: u64, name: &str, payload: Value| {
        let now = start + Duration::from_millis(ms);
        let event = ClaudeCode.translate(name, None, payload);
        agent.clock(now, WALL + ms);
        agent.apply("s", &event, SENT + ms * 1_000_000, now, &|_| None);
    };
    hook(0, "UserPromptSubmit", json!({}));
    hook(10, "PreToolUse", call("Bash", "a"));
    hook(11, "PermissionRequest", call("Bash", "a"));
    hook(12, "PreToolUse", call("Read", "b"));
    hook(
        600,
        "Notification",
        json!({"notification_type": "permission_prompt"}),
    );
    let mut ran = call("Bash", "a");
    ran["duration_ms"] = json!(40);
    hook(700, "PostToolUse", ran);
    let waits = |of: &Spans| {
        of.iter()
            .filter(|span| matches!(span.what, What::Waiting(_)))
            .count()
    };
    assert_eq!(waits(agent.spans()), 2);
    let shown = timeline(agent.spans(), None, WALL + 800).shown.unwrap();
    let lanes: Vec<_> = shown.lanes.iter().map(read).collect();
    assert_eq!(lanes[1], "permission 649 of 0: 11-660 ok");
    assert_eq!(shown.waited.ms, 649);
}

#[test]
fn a_dialog_nobody_asked_in_stays_when_it_is_in_no_known_one() {
    // From the very moment the known one began, or was given, it is that one again.
    for (at, again) in [(10, false), (11, true), (660, true), (661, false)] {
        let mut fed = Fed::asked();
        fed.begin(9, "Bash", "a");
        fed.begin(9, "Read", "b");
        let nobodys = |fed: &mut Fed, now: bool| {
            if now {
                fed.dialogs(at, &[(None, PERMISSION)]);
                fed.hook(at, "PostToolUse", call("Read", "b"));
                fed.dialogs(at, &[]);
            }
        };
        nobodys(&mut fed, at <= 11);
        fed.hook(11, "PermissionRequest", call("Bash", "a"));
        fed.dialogs(11, &[(None, PERMISSION)]);
        fed.hook(12, "PostToolUse", call("Read", "b"));
        fed.dialogs(12, &[]);
        nobodys(&mut fed, at > 11);
        fed.ran(700, "Bash", "a", 40);
        let lane = waits(&fed, 800).0;
        assert_eq!(
            lane.matches(',').count(),
            usize::from(!again),
            "{at}: {lane}"
        );
    }
    // Nor is another's, nor a question.
    for other in [(Some("x"), PERMISSION), (None, AgentState::WaitingAnswer)] {
        let mut fed = beside();
        fed.dialogs(600, &[other]);
        fed.ran(700, "Bash", "a", 40);
        let shown = fed.at(800).shown.unwrap();
        let waits = shown
            .lanes
            .iter()
            .filter(|lane| lane.kind != LaneKind::Tool);
        assert_eq!(waits.map(|lane| lane.bars.len()).sum::<usize>(), 2);
    }
}

#[test]
fn an_end_that_says_no_length_leaves_a_wait_with_none() {
    let mut fed = beside();
    fed.done(700, "Bash", "a");
    let wait = "permission 0 of 0: 11-700 unfinished".to_owned();
    assert_eq!(waits(&fed, 800), (wait, 0));
    assert_eq!(fed.lanes(800)[0], "Bash 0~ of 1: 700-700~ ok");
    // Nor does one cut with its turn.
    let mut fed = beside();
    let now = fed.now(700);
    fed.spans.cut(None, Outcome::Interrupted, WALL + 700, now);
    let wait = "permission 0 of 0: 11-700 unfinished".to_owned();
    assert_eq!(waits(&fed, 800), (wait, 0));
    assert_eq!(fed.lanes(800)[0], "Bash 0 of 1: 10-700 unfinished");
    // Nor a dialog nobody is known to have asked in, gone by then.
    let mut fed = Fed::asked();
    fed.dialogs(10, &[(None, PERMISSION)]);
    fed.begin(30, "Read", "b");
    fed.dialogs(30, &[]);
    let wait = "permission 0 of 0: 10-30 unfinished".to_owned();
    assert_eq!(waits(&fed, 800), (wait, 0));
}

#[test]
fn two_calls_that_ask_one_after_the_other_wait_each_until_it_ran() {
    let mut fed = beside();
    // "b" asks too, behind the first's dialog.
    fed.hook(13, "PermissionRequest", call("Read", "b"));
    fed.dialogs(13, &[(None, PERMISSION)]);
    fed.ran(50, "Bash", "a", 10);
    fed.dialogs(50, &[]);
    let one = "permission 29 of 0: 11-40 ok, 13- unfinished".to_owned();
    assert_eq!(waits(&fed, 60), (one, 29));
    fed.ran(100, "Read", "b", 20);
    let both = "permission 69 of 0: 11-40 ok, 13-80 ok".to_owned();
    assert_eq!(waits(&fed, 120), (both, 69));
    // In one dialog: until the last of them ran, and not known while one of them is not.
    let mut fed = Fed::asked();
    fed.begin(10, "Bash", "a");
    fed.begin(10, "Read", "b");
    fed.hook(11, "PermissionRequest", call("Bash", "a"));
    fed.dialogs(11, &[(None, PERMISSION)]);
    fed.hook(12, "PermissionRequest", call("Read", "b"));
    fed.ran(50, "Bash", "a", 10);
    fed.dialogs(50, &[]);
    let open = "permission 0 of 0: 11- unfinished".to_owned();
    assert_eq!(waits(&fed, 60), (open, 0));
    fed.ran(100, "Read", "b", 20);
    let both = "permission 69 of 0: 11-80 ok".to_owned();
    assert_eq!(waits(&fed, 120), (both, 69));
}

#[test]
fn only_its_own_dialogs_while_it_was_open_hold_a_call_up() {
    let mut fed = Fed::asked();
    // One before it, one after it, and one of a subagent.
    fed.dialogs(1, &[(None, PERMISSION)]);
    fed.dialogs(10, &[]);
    fed.begin(10, "Bash", "a");
    fed.hook(10, "PermissionRequest", call("Bash", "a"));
    fed.dialogs(12, &[(Some("x"), PERMISSION)]);
    fed.done(40, "Bash", "a");
    fed.dialogs(40, &[(None, PERMISSION)]);
    assert_eq!(fed.lanes(50)[1], "Bash 0~ of 1: 40-40~ ok");
    // Nor does any hold one that asked nothing.
    let mut fed = Fed::asked();
    fed.begin(10, "Read", "a");
    fed.dialogs(12, &[(None, PERMISSION)]);
    assert_eq!(fed.lanes(50)[0], "Read 40+ of 1: 10- running");
}

#[test]
fn a_call_nobody_ended_is_in_no_total() {
    let mut fed = Fed::asked();
    // One nobody ended, then one the user's Esc cut.
    fed.begin(10, "Bash", "a");
    fed.begin(30, "Bash", "b");
    fed.done(35, "Bash", "b");
    fed.begin(50, "Bash", "c");
    let now = fed.now(90);
    fed.spans.cut(None, Outcome::Interrupted, WALL + 90, now);
    // The next call does not show that it was over, the two may have run side by side: it ended by
    // the turn's end.
    let bash = "Bash 5 of 3: 10-90 unfinished, 30-35 ok, 50-90 unfinished";
    assert_eq!(fed.lanes(200), [bash]);
    assert_eq!(fed.at(200).turns[0].how, BarState::Interrupted);
    // Two begun together, both cut ten minutes later: neither is shorter than it may have been.
    let mut fed = Fed::asked();
    fed.begin(10, "Agent", "a");
    fed.begin(15, "Agent", "b");
    fed.hook(600_000, "Stop", json!({}));
    let both = "Agent 0 of 2: 10-600000 unfinished, 15-600000 unfinished";
    assert_eq!(fed.lanes(600_100), [both]);
    // A compaction runs alone: what came before it was over, what comes after shows it was.
    let mut fed = Fed::asked();
    fed.begin(10, "Bash", "a");
    fed.hook(30, "PreCompact", json!({}));
    fed.begin(40, "Bash", "b");
    fed.hook(60, "Stop", json!({}));
    let lanes = [
        "Bash 0 of 2: 10-30 unfinished, 40-60 unfinished",
        "compaction 0 of 0: 30-40 unfinished",
    ];
    assert_eq!(fed.lanes(80), lanes);
    // Refused at its dialog: nothing says so, nor since when.
    let mut fed = Fed::asked();
    fed.begin(10, "Bash", "a");
    fed.hook(11, "PermissionRequest", call("Bash", "a"));
    fed.dialogs(11, &[(None, PERMISSION)]);
    fed.begin(40, "Read", "b");
    fed.dialogs(40, &[]);
    fed.hook(60, "Stop", json!({}));
    let lanes = [
        "Bash 0 of 1: 10-60 unfinished",
        "permission 0 of 0: 11-60 unfinished",
        "Read 0 of 1: 40-60 unfinished",
    ];
    assert_eq!(fed.lanes(60), lanes);
    // A dialog cut with its turn was open until then.
    let mut fed = Fed::asked();
    fed.dialogs(10, &[(None, PERMISSION)]);
    fed.hook(30, "Stop", json!({}));
    assert_eq!(fed.lanes(60), ["permission 20~ of 0: 10-30~ interrupted"]);
}

#[test]
fn each_dialog_has_a_lane_and_together_they_count_once() {
    let mut fed = Fed::asked();
    fed.hook(1, "SubagentStart", by("x", json!({})));
    let (plan, answer) = (AgentState::WaitingPlan, AgentState::WaitingAnswer);
    fed.dialogs(10, &[(None, plan), (Some("x"), PERMISSION)]);
    fed.dialogs(30, &[(Some("x"), PERMISSION), (Some("unknown"), answer)]);
    fed.dialogs(40, &[]);
    fed.dialogs(60, &[(None, answer)]);
    let lanes = [
        "Explore 69+ of 0: 1- running",
        "plan 20 of 0: 10-30 ok",
        "permission 0 of 0: 10-40 unfinished Explore",
        "answer 20+ of 0: 30-40 ok subagent, 60- running",
    ];
    assert_eq!(fed.lanes(70), lanes);
    let waited = Total {
        ms: 40,
        running: true,
        unsure: false,
    };
    assert_eq!(fed.at(70).shown.unwrap().waited, waited);
}

#[test]
fn a_subagent_has_its_own_lane_in_the_turn_it_started_in_and_may_outlive_it() {
    let mut fed = Fed::asked();
    fed.begin(5, "Agent", "a");
    fed.hook(10, "SubagentStart", by("x", json!({})));
    fed.hook(11, "SubagentStart", by("y", json!({})));
    fed.hook(12, "PreToolUse", by("x", call("Grep", "g")));
    fed.hook(15, "PostToolUse", by("x", call("Grep", "g")));
    fed.hook(20, "SubagentStop", by("y", json!({})));
    fed.done(21, "Agent", "a");
    fed.hook(30, "Stop", json!({}));
    let shown = fed.at(50).shown.unwrap();
    let lanes: Vec<_> = shown.lanes.iter().map(read).collect();
    let running = [
        "Agent 16 of 1: 5-21 ok",
        "Explore 40+ of 1: 10- running",
        "Explore 9 of 0: 11-20 ok",
    ];
    assert_eq!(lanes, running);
    // The turn's own time stops with it, the picture's goes on with the subagent.
    let turn = &fed.at(50).turns[0];
    assert_eq!((turn.ms, turn.calls, shown.ms), (30, 2, 50));
    // What it does in the next turn is still of the turn it started in; run again, of the new.
    fed.hook(60, "UserPromptSubmit", json!({}));
    fed.hook(70, "PreToolUse", by("x", call("Grep", "h")));
    fed.hook(72, "PreCompact", by("x", json!({})));
    fed.hook(75, "PostCompact", by("x", json!({})));
    fed.hook(80, "SubagentStop", by("x", json!({})));
    assert_eq!(fed.lanes(80), [""; 0]);
    let first = timeline(&fed.spans, Some(1), WALL + 90).shown.unwrap();
    assert_eq!(read(&first.lanes[1]), "Explore 70 of 2: 10-80 ok");
    assert_eq!(read(&first.lanes[3]), "compaction 3 of 0: 72-75 ok Explore");
    assert_eq!(first.ms, 80);
    fed.hook(85, "SubagentStart", by("x", json!({})));
    assert_eq!(fed.lanes(90), ["Explore 5+ of 0: 25- running"]);
}

#[test]
fn a_subagent_that_ran_twice_has_one_lane_and_one_that_went_silent_no_total() {
    let mut fed = Fed::asked();
    fed.hook(10, "SubagentStart", by("x", json!({})));
    fed.hook(20, "SubagentStop", by("x", json!({})));
    fed.hook(30, "SubagentStart", by("x", json!({})));
    let now = fed.now(50);
    fed.spans
        .cut(Some("x"), Outcome::Unfinished, WALL + 50, now);
    let lanes = ["Explore 10 of 0: 10-20 ok, 30-50 unfinished"];
    assert_eq!(fed.lanes(60), lanes);
    let shown = fed.at(60).shown.unwrap();
    assert_eq!((shown.lanes[0].total.running, shown.ms), (false, 60));
}

#[test]
fn what_the_agent_did_between_two_turns_is_in_none() {
    let mut fed = Fed::asked();
    fed.hook(10, "Stop", json!({}));
    fed.hook(20, "PreCompact", json!({}));
    fed.hook(30, "PostCompact", json!({}));
    assert_eq!(fed.lanes(40), [""; 0]);
    // One begun as it ended is in it, within its time.
    let mut fed = Fed::asked();
    fed.hook(10, "Stop", json!({}));
    fed.hook(10, "PreCompact", json!({}));
    assert_eq!(fed.lanes(40), ["compaction 0 of 0: 10-10 unfinished"]);
}

#[test]
fn what_the_bounds_dropped_is_said() {
    let mut fed = Fed::asked();
    fed.begin(1, "Bash", "first");
    fed.done(2, "Bash", "first");
    fed.hook(3, "Stop", json!({}));
    fed.hook(4, "UserPromptSubmit", json!({}));
    // As many as fit with the two turns and the first's call.
    for n in 0..SPANS as u64 - 3 {
        fed.begin(5 + n, "Read", &n.to_string());
        fed.done(5 + n, "Read", &n.to_string());
    }
    let said = |fed: &Fed| {
        let told = fed.at(9000);
        (told.turns.len(), told.earlier, told.shown.unwrap().partial)
    };
    assert_eq!(said(&fed), (2, false, false));
    // The first turn's call goes, then that turn, then the calls of the one under way.
    fed.begin(8000, "Edit", "x");
    assert_eq!(said(&fed), (2, false, false));
    let first = timeline(&fed.spans, Some(1), WALL + 9000).shown.unwrap();
    assert_eq!((first.partial, first.lanes.len()), (true, 0));
    fed.begin(8001, "Edit", "y");
    assert_eq!(said(&fed), (1, true, false));
    fed.begin(8002, "Edit", "z");
    assert_eq!(said(&fed), (1, true, true));
    assert_eq!(fed.at(9000).turns[0].calls, SPANS as u32 - 1);
    // It is still there, less its first calls, once it ended and the next, whole, began.
    fed.hook(8003, "Stop", json!({}));
    fed.hook(8004, "UserPromptSubmit", json!({}));
    assert_eq!(said(&fed), (2, true, false));
    assert_eq!(fed.at(9000).turns[1].calls, SPANS as u32 - 2);
    // A first turn that lost calls has none before it.
    let mut long = Fed::asked();
    for n in 0..SPANS as u64 {
        long.begin(5 + n, "Read", &n.to_string());
        long.done(5 + n, "Read", &n.to_string());
    }
    assert_eq!(said(&long), (1, false, true));
}

#[test]
fn a_subagents_run_whose_turn_is_gone_is_in_no_other() {
    let mut fed = Fed::new();
    fed.hook(0, "SubagentStart", by("x", json!({})));
    fed.hook(5, "UserPromptSubmit", json!({}));
    fed.hook(6, "PreToolUse", by("x", call("Grep", "g")));
    // One whose start never came is of the turn it was seen in.
    fed.dialogs(7, &[(Some("y"), PERMISSION)]);
    assert_eq!(fed.lanes(10), ["permission 3+~ of 0: 2-~ running subagent"]);
    assert_eq!(fed.at(10).turns[0].calls, 0);
}

#[test]
fn a_clock_set_back_makes_no_time_negative() {
    let mut fed = Fed::asked();
    fed.begin(50, "Bash", "a");
    let event = ClaudeCode.translate("PostToolUse", None, call("Bash", "a"));
    let at = At {
        sent_ns: SENT + 60_000_000,
        ms: WALL - 1000,
        now: fed.now(60),
    };
    fed.spans.follow(&event, at);
    assert_eq!(fed.lanes(100), ["Bash 0 of 1: 0-0 ok"]);
    // As the whole of it is, seen from before it began.
    let mut fed = Fed::asked();
    fed.begin(50, "Bash", "a");
    let told = timeline(&fed.spans, None, WALL - 1);
    assert_eq!(told.turns[0].ms, 0);
    assert_eq!(
        read(&told.shown.unwrap().lanes[0]),
        "Bash 0+ of 1: 0- running"
    );
}

/// A small deterministic generator for the property tests (no `proptest` in the workspace).
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 32) as usize % n
    }
}

/// Any hooks, of the agent and two subagents, in almost any order, some twice, some lost.
fn random(rng: &mut Rng) -> Fed {
    const NAMES: [&str; 12] = [
        "UserPromptSubmit",
        "PreToolUse",
        "PreToolUse",
        "PreToolUse",
        "PostToolUse",
        "PostToolUse",
        "PostToolUseFailure",
        "PermissionRequest",
        "Stop",
        "SubagentStart",
        "SubagentStop",
        "PreCompact",
    ];
    let mut fed = Fed::new();
    let mut ms = 20;
    for _ in 0..rng.below(40) {
        ms += rng.below(12) as u64;
        let late = rng.below(20) as u64;
        let mut payload = call(["Bash", "Read"][rng.below(2)], &rng.below(9).to_string());
        if rng.below(2) == 0 {
            payload["duration_ms"] = json!(rng.below(40));
        }
        let who = [None, None, Some("x"), Some("y")][rng.below(4)];
        if let Some(id) = who {
            payload = by(id, payload);
        }
        fed.hook(ms - late, NAMES[rng.below(NAMES.len())], payload);
        let dialogs = [(who, PERMISSION)];
        let open = &dialogs[..rng.below(2)];
        fed.dialogs(ms, open);
    }
    fed
}

/// The milliseconds of `bars` whose length is known, each once: the slow and plain answer.
fn counted(bars: &[&Bar], now: u64) -> u64 {
    let known = |bar: &&&Bar| bar.how != BarState::Unfinished && bar.how != BarState::Asking;
    let known: Vec<_> = bars.iter().filter(known).collect();
    let within = |ms: &u64| {
        let covers = |bar: &&&&Bar| bar.start <= *ms && *ms < bar.end.unwrap_or(now);
        known.iter().any(|bar| covers(&bar))
    };
    (0..now).filter(within).count() as u64
}

#[test]
fn any_events_make_totals_that_fit_their_turn() {
    let mut rng = Rng(0x2545_f491);
    let mut seen = (0, 0);
    for _ in 0..3000 {
        let fed = random(&mut rng);
        let at = 700;
        let told = fed.at(at);
        for turn in &told.turns {
            let shown = timeline(&fed.spans, Some(turn.n), told.at_ms)
                .shown
                .unwrap();
            let now = at - (turn.start_ms - WALL);
            assert!(turn.ms <= shown.ms && shown.ms <= now);
            let mut numbers = std::collections::HashSet::new();
            for lane in &shown.lanes {
                let bars: Vec<&Bar> = lane.bars.iter().collect();
                assert_eq!(lane.total.ms, counted(&bars, now), "{}", read(lane));
                // The agent's own is never more than its turn, a subagent's than the picture.
                let own = lane.kind == LaneKind::Tool;
                assert!(lane.total.ms <= if own { turn.ms } else { shown.ms });
                let grows = bars.iter().any(|bar| bar.how == BarState::Running);
                assert_eq!(lane.total.running, grows);
                assert_eq!(lane.total.unsure, bars.iter().any(|bar| bar.unsure));
                assert!(bars.is_sorted_by_key(|bar| bar.start));
                for bar in bars {
                    let dialog = lane.kind == LaneKind::Permission;
                    let may = dialog && bar.how == BarState::Unfinished;
                    assert!(bar.end.is_none() || bar.how != BarState::Running);
                    assert!(bar.end.is_some() || bar.how == BarState::Running || may);
                    // What is not known is said of a wait, or of a call that had one.
                    let may = [BarState::Unfinished, BarState::Asking];
                    assert!(!bar.unsure || !may.contains(&bar.how), "{}", read(lane));
                    assert!(numbers.insert(bar.n), "one number a bar");
                    let end = bar.end.unwrap_or(now);
                    assert!(bar.start <= end && end <= shown.ms, "{}", read(lane));
                    seen.0 += 1;
                }
            }
            let waits = shown.lanes.iter();
            let waits = waits.filter(|lane| lane.kind == LaneKind::Permission);
            let waits: Vec<&Bar> = waits.flat_map(|lane| &lane.bars).collect();
            assert_eq!(shown.waited.ms, counted(&waits, now));
            seen.1 += 1;
        }
        // Nothing is in two turns, nor a turn told twice.
        let calls: u32 = told.turns.iter().map(|turn| turn.calls).sum();
        assert!(calls as usize <= fed.spans.iter().filter_map(Span::call).count());
    }
    assert!(seen.0 > 10_000 && seen.1 > 3000, "{seen:?}");
}

#[test]
fn the_most_it_can_hold_fits_a_frame_with_no_word_of_a_call() {
    let mut fed = Fed::asked();
    for n in 0..SPANS as u64 {
        // As many lanes as calls, their names the longest and dearest to write.
        let tool = format!("{n:04}{}", "\"".repeat(80));
        fed.begin(n, &tool, &n.to_string());
        fed.done(n + 1, &tool, &n.to_string());
    }
    let timeline = fed.at(SPANS as u64);
    assert_eq!(timeline.shown.as_ref().unwrap().lanes.len(), SPANS - 1);
    let message = Control::Timeline {
        id: "s".repeat(256),
        timeline,
    };
    let frame = Frame::control(0, &message);
    assert!(frame.payload.len() < MAX_PAYLOAD / 4);
    assert!(!String::from_utf8_lossy(&frame.payload).contains("MARKER"));
}

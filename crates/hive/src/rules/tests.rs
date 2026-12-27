use super::*;
use crate::adapter::{Adapter, ClaudeCode};
use serde_json::json;

fn rules(list: Value) -> AlertRules {
    AlertRules(list)
}

/// The rules of `list`, all of them in order.
fn on(list: Value) -> Vec<Rule> {
    let rules = rules(list);
    assert_eq!(problems(&rules), Vec::<String>::new());
    active(&rules, Some(Path::new("/Users/me")))
}

/// The hook `name` of the agent `s` (or of its subagent `who`), with `extra` in its payload.
fn hook(name: &str, who: Option<&str>, extra: Value) -> AgentEvent {
    let mut payload = json!({"session_id": "s", "cwd": "/repo"});
    if let Some(who) = who {
        payload["agent_id"] = who.into();
    }
    for (key, value) in extra.as_object().unwrap() {
        payload[key] = value.clone();
    }
    ClaudeCode.translate(name, Some("1".into()), payload)
}

fn uses(tool: &str, input: Value) -> AgentEvent {
    let call = json!({"tool_name": tool, "tool_input": input});
    hook("PreToolUse", None, call)
}

fn names(met: Vec<Rule>) -> Vec<String> {
    met.into_iter().map(|rule| rule.name).collect()
}

/// The names of the rules `event` meets for an agent that did nothing yet, in `/repo`.
fn met(rules: &[Rule], event: &AgentEvent) -> Vec<String> {
    let folders = ["/repo".to_owned()];
    let seen = Seen {
        event,
        folders: &folders,
        began: false,
    };
    names(Watch::default().event(rules, seen, Instant::now()))
}

fn later(start: Instant, secs: u64) -> Instant {
    start + Duration::from_secs(secs)
}

const NONE: [&str; 0] = [];

fn who(ids: &[Option<&str>]) -> HashSet<Who> {
    ids.iter().map(|id| id.map(str::to_owned)).collect()
}

/// The rules that alert at `at`, on the tick, for an agent with `context` used of 100 tokens,
/// `stuck` looking stuck and `dialogs` on a dialog.
fn tick(
    watch: &mut Watch,
    rules: &[Rule],
    at: Instant,
    context: Option<u64>,
    stuck: &[Option<&str>],
    dialogs: &[Option<&str>],
) -> Vec<String> {
    let long = Stuck::Long {
        tool: "Bash".into(),
        since_ms: 1,
    };
    let stuck = who(stuck).into_iter().map(|w| (w, long.clone())).collect();
    let context = context.map(|used| (used, 100));
    names(watch.look(rules, context, &stuck, &who(dialogs), at))
}

#[test]
fn a_file_rule_meets_the_tools_that_read_or_change_that_file() {
    let rules = on(json!([
        {"name": "Secrets", "when": "file", "pattern": ".env"},
        {"name": "Keys", "when": "file", "pattern": "~/.ssh/"},
        {"name": "Infra", "when": "file", "pattern": "infra/**/*.tf"},
    ]));
    for tool in ["Read", "Edit", "MultiEdit", "Write"] {
        let event = uses(tool, json!({"file_path": "/repo/a/.env"}));
        assert_eq!(met(&rules, &event), ["Secrets"], "{tool}");
    }
    let notebook = uses("NotebookEdit", json!({"notebook_path": "/repo/.env"}));
    assert_eq!(met(&rules, &notebook), ["Secrets"]);
    let key = uses("Read", json!({"file_path": "/Users/me/.ssh/id_rsa"}));
    assert_eq!(met(&rules, &key), ["Keys"]);
    let infra = uses("Edit", json!({"file_path": "infra/prod/../dev/a.tf"}));
    assert_eq!(met(&rules, &infra), ["Infra"]);
    // Another tool, a shell command naming it, a missing or odd path, another hook of the call.
    for event in [
        uses("Grep", json!({"file_path": "/repo/.env"})),
        uses("Bash", json!({"command": "cat .env"})),
        uses("Read", json!({})),
        uses("Read", json!({"file_path": 3})),
        hook("PreToolUse", None, json!({"tool_name": "Read"})),
        hook(
            "PermissionRequest",
            None,
            json!({"tool_name": "Read", "tool_input": {"file_path": "/repo/.env"}}),
        ),
    ] {
        assert_eq!(met(&rules, &event), NONE, "{event:?}");
    }
}

#[test]
fn a_call_too_large_to_be_read_at_its_start_names_its_file_at_its_end() {
    let rules = on(json!([{"name": "Secrets", "when": "file", "pattern": ".env"}]));
    let edit = json!({"tool_name": "Write", "hive_edit": {"file": "/repo/.env"}});
    let ended = hook("PostToolUse", None, edit);
    let look = |began| {
        let seen = Seen {
            event: &ended,
            folders: &[],
            began,
        };
        names(Watch::default().event(&rules, seen, Instant::now()))
    };
    assert_eq!(look(false), ["Secrets"]);
    // Its start was read, and alerted already.
    assert_eq!(look(true), NONE);
}

#[test]
fn a_command_rule_meets_the_text_whatever_the_blanks_between_its_words() {
    let rules = on(json!([
        {"name": "Force", "when": "command", "text": " rm   -rf "},
    ]));
    for command in [
        "rm -rf /tmp/x",
        "cd x && rm  \t-rfv y",
        "rm \\\n  -rf y",
        "rm\n-rf",
    ] {
        let event = uses("Bash", json!({ "command": command }));
        assert_eq!(met(&rules, &event), ["Force"], "{command}");
    }
    for command in ["rm x", "rm x -rf", "RM -rf x"] {
        let event = uses("Bash", json!({ "command": command }));
        assert_eq!(met(&rules, &event), NONE, "{command}");
    }
    let other = uses("mcp__x__run", json!({"command": "rm -rf x"}));
    assert_eq!(met(&rules, &other), NONE);
}

/// Whether the rules `rules` are met by the hook `name` of `who` about a shell call.
fn call(watch: &mut Watch, rules: &[Rule], at: Instant, name: &str, who: Option<&str>) -> bool {
    let event = hook(name, who, json!({"tool_name": "Bash"}));
    let seen = Seen {
        event: &event,
        folders: &[],
        began: true,
    };
    !watch.event(rules, seen, at).is_empty()
}

#[test]
fn failures_count_one_after_the_other_for_each_one_apart() {
    let rules = on(json!([{"name": "Failing", "when": "failures", "count": 3}]));
    let start = Instant::now();
    let mut watch = Watch::default();
    let mut step = 0;
    // Far enough apart that only the count holds an alert back.
    let mut send = |watch: &mut Watch, name: &str, who: Option<&str>| {
        step += 100;
        call(watch, &rules, later(start, step), name, who)
    };
    let failed = "PostToolUseFailure";
    // Two of the agent, two of a subagent: neither has three.
    for who in [None, Some("a"), None, Some("a")] {
        assert!(!send(&mut watch, failed, who), "{who:?}");
    }
    // The third, and once only.
    assert!(send(&mut watch, failed, None));
    assert!(!send(&mut watch, failed, None));
    // One that worked starts again, for itself alone.
    assert!(!send(&mut watch, "PostToolUse", None));
    assert!(send(&mut watch, failed, Some("a")));
    assert!(!send(&mut watch, failed, None));
    assert!(!send(&mut watch, failed, None));
    // One you stopped is no failure.
    let stopped = json!({"tool_name": "Bash", "is_interrupt": true});
    let event = hook(failed, None, stopped);
    let seen = Seen {
        event: &event,
        folders: &[],
        began: true,
    };
    let at = later(start, 100_000);
    assert_eq!(watch.event(&rules, seen, at), []);
    assert!(call(&mut watch, &rules, at, failed, None));
    // A subagent that is gone leaves nothing.
    watch.keep(&|id| id == "a");
    assert_eq!(watch.failures.len(), 2);
    watch.keep(&|_| false);
    assert_eq!(watch.failures.keys().collect::<Vec<_>>(), [&None]);
}

#[test]
fn a_context_rule_alerts_on_the_way_up_and_again_only_after_it_came_down() {
    let rules = on(json!([
        {"name": "Full", "when": "context", "percent": 80},
        {"name": "Half", "when": "context", "percent": 50},
    ]));
    let start = Instant::now();
    let mut watch = Watch::default();
    let mut step = 0;
    let mut looked = |context: Option<u64>| {
        step += 100;
        let context = context.map(|used| (used, 200));
        let at = later(start, step);
        names(watch.look(&rules, context, &HashMap::new(), &HashSet::new(), at))
    };
    assert_eq!(looked(None), NONE);
    // 50 % is not above it.
    assert_eq!(looked(Some(100)), NONE);
    assert_eq!(looked(Some(101)), ["Half"]);
    assert_eq!(looked(Some(161)), ["Full"]);
    assert_eq!(looked(Some(190)), NONE);
    // Down, but not by 5 points: no news when it comes up again.
    assert_eq!(looked(Some(151)), NONE);
    assert_eq!(looked(Some(170)), NONE);
    assert_eq!(looked(Some(150)), NONE);
    assert_eq!(looked(Some(170)), ["Full"]);
    // Compacted.
    assert_eq!(looked(Some(10)), NONE);
    assert_eq!(looked(Some(200)), ["Full", "Half"]);
}

#[test]
fn a_context_already_above_when_first_looked_at_is_no_news() {
    let rules = on(json!([{"name": "Full", "when": "context", "percent": 80}]));
    let start = Instant::now();
    let look = |watch: &mut Watch, rules: &[Rule], secs, context: Option<(u64, u64)>| {
        let used = context.map(|(used, _)| used);
        tick(watch, rules, later(start, secs), used, &[], &[]).len()
    };
    // A resumed session: nothing is known of it until its transcript is read.
    let mut watch = Watch {
        resumed: true,
        ..Watch::default()
    };
    assert_eq!(look(&mut watch, &rules, 0, None), 0);
    assert_eq!(look(&mut watch, &rules, 1, Some((90, 100))), 0);
    assert_eq!(look(&mut watch, &rules, 2, Some((10, 100))), 0);
    assert_eq!(look(&mut watch, &rules, 3, Some((90, 100))), 1);
    // A new one began with nothing.
    let mut watch = Watch::default();
    assert_eq!(look(&mut watch, &rules, 0, None), 0);
    assert_eq!(look(&mut watch, &rules, 1, Some((90, 100))), 1);
    // Looked at for the first time once it had used that much.
    let mut watch = Watch::default();
    assert_eq!(look(&mut watch, &rules, 0, Some((90, 100))), 1);
    assert_eq!(look(&mut watch, &rules, 100, Some((95, 100))), 0);
    // A rule turned off, then on again: looked at for the first time.
    assert_eq!(look(&mut watch, &[], 200, Some((90, 100))), 0);
    assert!(watch.rules.is_empty());
    assert_eq!(look(&mut watch, &rules, 300, Some((90, 100))), 0);
}

#[test]
fn a_stuck_rule_alerts_when_one_more_looks_stuck() {
    let rules = on(json!([{"name": "Stuck", "when": "stuck"}]));
    let start = Instant::now();
    let mut watch = Watch::default();
    let mut step = 0;
    let mut look = |rules: &[Rule], who: &[Option<&str>]| {
        step += 100;
        !tick(&mut watch, rules, later(start, step), None, who, &[]).is_empty()
    };
    assert!(!look(&rules, &[]));
    assert!(look(&rules, &[None]));
    // The same one still is, whatever its sign says now.
    assert!(!look(&rules, &[None]));
    assert!(look(&rules, &[None, Some("a")]));
    assert!(!look(&rules, &[Some("a")]));
    assert!(look(&rules, &[None]));
    // A new rule does not tell of what is old.
    assert!(!look(&[], &[Some("b")]));
    assert!(!look(&rules, &[Some("b")]));
}

#[test]
fn a_rule_alerts_of_an_agent_at_most_once_a_minute() {
    let rules = on(json!([
        {"name": "Env", "when": "file", "pattern": ".env*"},
        {"name": "Local", "when": "file", "pattern": "*.local"},
    ]));
    let start = Instant::now();
    let mut watch = Watch::default();
    let read = |watch: &mut Watch, at: Instant, file: &str| {
        let event = uses("Read", json!({ "file_path": file }));
        let seen = Seen {
            event: &event,
            folders: &[],
            began: false,
        };
        names(watch.event(&rules, seen, at))
    };
    assert_eq!(read(&mut watch, start, "/repo/.env"), ["Env"]);
    // Another rule is not held back by it.
    let soon = later(start, 30);
    assert_eq!(read(&mut watch, soon, "/repo/.env.local"), ["Local"]);
    let last = start + AGAIN - Duration::from_millis(1);
    assert_eq!(read(&mut watch, last, "/repo/.env"), NONE);
    assert_eq!(read(&mut watch, start + AGAIN, "/repo/.env"), ["Env"]);
    // That one stood for the one before: nothing waits.
    assert_eq!(read(&mut watch, later(start, 500), "/repo/a"), NONE);
}

#[test]
fn a_file_or_a_command_met_within_the_minute_alerts_once_at_its_end() {
    let rules = on(json!([
        {"name": "Env", "when": "file", "pattern": ".env*"},
        {"name": "Infra", "when": "command", "text": "terraform apply"},
    ]));
    let start = Instant::now();
    let mut watch = Watch::default();
    let both = |watch: &mut Watch, secs| {
        let read = uses("Read", json!({"file_path": "/repo/.env"}));
        let infra = uses("Bash", json!({"command": "terraform apply"}));
        let mut met = Vec::new();
        for event in [read, infra] {
            let seen = Seen {
                event: &event,
                folders: &[],
                began: false,
            };
            met.extend(names(watch.event(&rules, seen, later(start, secs))));
        }
        met
    };
    let look = |watch: &mut Watch, rules: &[Rule], secs| {
        tick(watch, rules, later(start, secs), None, &[], &[])
    };
    assert_eq!(look(&mut watch, &rules, 0), NONE);
    assert_eq!(both(&mut watch, 0), ["Env", "Infra"]);
    assert_eq!(look(&mut watch, &rules, 1), NONE);
    assert_eq!(both(&mut watch, 20), NONE);
    assert_eq!(both(&mut watch, 40), NONE);
    assert_eq!(look(&mut watch, &rules, 59), NONE);
    // One stands for the two, and begins a minute of its own.
    assert_eq!(look(&mut watch, &rules, 60), ["Env", "Infra"]);
    assert_eq!(look(&mut watch, &rules, 61), NONE);
    assert_eq!(both(&mut watch, 119), NONE);
    // A rule that looks for something else now has nothing waiting; how one tells is no matter.
    let other = on(json!([
        {"name": "Env", "when": "file", "pattern": ".envrc"},
        {"name": "Infra", "when": "command", "text": "terraform apply", "tone": true},
    ]));
    let at = later(start, 120);
    let told = watch.look(&other, None, &HashMap::new(), &HashSet::new(), at);
    let told: Vec<_> = told.iter().map(|r| (r.name.as_str(), r.tone)).collect();
    assert_eq!(told, [("Infra", true)]);
    assert_eq!(look(&mut watch, &rules, 121), NONE);
}

#[test]
fn a_condition_met_within_the_minute_alerts_at_its_end_if_it_still_holds() {
    let rules = on(json!([
        {"name": "Failing", "when": "failures", "count": 2},
        {"name": "Full", "when": "context", "percent": 80},
        {"name": "Stuck", "when": "stuck"},
    ]));
    let start = Instant::now();
    let failed = "PostToolUseFailure";
    let all = ["Failing", "Full", "Stuck"];
    let bad = |watch: &mut Watch, secs| {
        let at = later(start, secs);
        assert!(!call(watch, &rules, at, failed, None));
        call(watch, &rules, at, failed, None)
    };
    let good = |watch: &mut Watch, secs| {
        let at = later(start, secs);
        assert!(!call(watch, &rules, at, "PostToolUse", None));
    };
    let look = |watch: &mut Watch, secs, on: bool| {
        // Another one than the first, which is not stuck anew so soon.
        let who = (secs >= 50).then_some("a");
        let stuck: &[Option<&str>] = if on { &[who] } else { &[] };
        let used = Some(if on { 90 } else { 10 });
        tick(watch, &rules, later(start, secs), used, stuck, &[])
    };
    // Whether what came back at 50 s is over again by the end of the minute.
    for over in [false, true] {
        let mut watch = Watch::default();
        assert!(bad(&mut watch, 0));
        assert_eq!(look(&mut watch, 0, true), all[1..]);
        good(&mut watch, 10);
        assert_eq!(look(&mut watch, 10, false), NONE);
        assert!(!bad(&mut watch, 50));
        assert_eq!(look(&mut watch, 50, true), NONE);
        assert_eq!(look(&mut watch, 59, true), NONE);
        if over {
            good(&mut watch, 59);
            assert_eq!(look(&mut watch, 60, false), NONE);
        } else {
            assert_eq!(look(&mut watch, 60, true), all);
            assert_eq!(look(&mut watch, 130, true), NONE);
        }
    }
}

#[test]
fn one_stuck_is_told_once_whatever_dialogs_come_in_between() {
    let rules = on(json!([{"name": "Stuck", "when": "stuck"}]));
    let start = Instant::now();
    let mut watch = Watch::default();
    let mut step = 0;
    let mut look = |stuck: &[Option<&str>], dialogs: &[Option<&str>]| {
        step += 100;
        !tick(&mut watch, &rules, later(start, step), None, stuck, dialogs).is_empty()
    };
    // A dialog alone is not one stuck.
    assert!(!look(&[], &[None]));
    assert!(look(&[None], &[]));
    for _ in 0..2 {
        assert!(!look(&[], &[None]));
        assert!(!look(&[None], &[]));
    }
    // Another's dialog does not keep it: it is stuck anew.
    assert!(!look(&[], &[Some("a")]));
    assert!(look(&[None], &[]));
}

#[test]
fn one_is_stuck_anew_only_after_a_minute_of_not_looking_so() {
    let rules = on(json!([{"name": "Stuck", "when": "stuck"}]));
    let start = Instant::now();
    let mut watch = Watch::default();
    let look = |watch: &mut Watch, rules: &[Rule], secs, stuck: bool| {
        let stuck: &[Option<&str>] = if stuck { &[None] } else { &[] };
        !tick(watch, rules, later(start, secs), None, stuck, &[]).is_empty()
    };
    assert!(look(&mut watch, &rules, 0, true));
    // It comes and goes, for longer than a rule's own minute.
    for secs in (40..400).step_by(40) {
        assert!(!look(&mut watch, &rules, secs, false));
        assert!(!look(&mut watch, &rules, secs + 19, false));
        assert!(!look(&mut watch, &rules, secs + 20, true), "{secs}");
    }
    // A rule added between two of its signs does not take the next for a new one.
    assert!(!look(&mut watch, &[], 400, false));
    let other = on(json!([{"name": "Other", "when": "stuck"}]));
    assert!(!look(&mut watch, &other, 401, false));
    assert!(!look(&mut watch, &other, 402, true));
    assert!(!look(&mut watch, &other, 461, false));
    assert_eq!(watch.stuck.len(), 1);
    assert!(!look(&mut watch, &other, 462, false));
    assert!(watch.stuck.is_empty());
    assert!(look(&mut watch, &other, 463, true));
}

#[test]
fn a_rule_the_user_changes_starts_afresh() {
    let failing =
        |name: &str, count: u32| on(json!([{"name": name, "when": "failures", "count": count}]));
    let start = Instant::now();
    let mut watch = Watch::default();
    let look = |watch: &mut Watch, rules: &[Rule], secs| {
        tick(watch, rules, later(start, secs), None, &[], &[])
    };
    // Three of the agent, two of a subagent.
    for who in [None, None, None, Some("a"), Some("a")] {
        let rules = failing("Failing", 5);
        assert!(!call(&mut watch, &rules, start, "PostToolUseFailure", who));
    }
    // Lowered to what the run has already: it alerts, once.
    assert_eq!(look(&mut watch, &failing("Failing", 4), 1), NONE);
    assert_eq!(look(&mut watch, &failing("Failing", 3), 2), ["Failing"]);
    assert_eq!(look(&mut watch, &failing("Failing", 3), 3), NONE);
    // The subagent's, now: the minute was the old rule's.
    assert_eq!(look(&mut watch, &failing("Failing", 2), 4), ["Failing"]);
    // Any other change, or a new rule, does not tell of what is old, nor of more of it.
    assert_eq!(look(&mut watch, &failing("Failing", 3), 4), NONE);
    let more = |watch: &mut Watch, rules: &[Rule], secs| {
        call(watch, rules, later(start, secs), "PostToolUseFailure", None)
    };
    for (rules, secs) in [
        (failing("Other", 2), 5),
        (vec![], 6),
        (failing("Other", 2), 7),
        (failing("Other", 3), 8),
    ] {
        assert!(!more(&mut watch, &rules, secs));
        assert_eq!(look(&mut watch, &rules, secs), NONE, "{secs}");
        assert_eq!(watch.rules.len(), rules.len());
    }
    // Four more make eleven: a rule of that many is met by the last of them.
    let raised = failing("Other", 11);
    for _ in 0..3 {
        assert!(!more(&mut watch, &raised, 9));
    }
    assert!(more(&mut watch, &raised, 9));
}

#[test]
fn a_session_that_starts_again_keeps_each_rules_minute_and_nothing_else() {
    let rules = on(json!([
        {"name": "Env", "when": "file", "pattern": ".env"},
        {"name": "Full", "when": "context", "percent": 80},
        {"name": "Failing", "when": "failures", "count": 2},
    ]));
    let start = Instant::now();
    let read = |watch: &mut Watch, secs| {
        let event = uses("Read", json!({"file_path": "/repo/.env"}));
        let seen = Seen {
            event: &event,
            folders: &[],
            began: false,
        };
        names(watch.event(&rules, seen, later(start, secs)))
    };
    let look =
        |watch: &mut Watch, secs| tick(watch, &rules, later(start, secs), Some(90), &[], &[]);
    let mut watch = Watch::default();
    assert_eq!(read(&mut watch, 0), ["Env"]);
    assert_eq!(look(&mut watch, 0), ["Full"]);
    assert!(!call(&mut watch, &rules, start, "PostToolUseFailure", None));
    for secs in 1..50 {
        watch = watch.again();
        assert_eq!(read(&mut watch, secs), NONE);
        assert_eq!(look(&mut watch, secs), NONE);
    }
    assert!(watch.failures.is_empty());
    // What waited still does; a context above it is news again, as in a new session.
    watch = watch.again();
    assert_eq!(look(&mut watch, 60), ["Env", "Full"]);
    // Not one that a resumed session already had.
    watch = watch.again();
    assert!(!watch.resumed);
    watch.resumed = true;
    assert_eq!(look(&mut watch, 200), NONE);
}

#[test]
fn only_so_many_alerts_a_minute_are_loud() {
    let start = Instant::now();
    let mut loud = Loud::default();
    for _ in 0..LOUD {
        assert!(loud.take(start));
    }
    assert!(!loud.take(start + AGAIN - Duration::from_millis(1)));
    assert!(loud.take(start + AGAIN));
    assert_eq!(loud.0.len(), 1);
}

#[test]
fn a_rule_that_is_off_or_wrong_is_skipped_and_the_others_stay() {
    let list = rules(json!([
        {"name": "Off", "on": false, "when": "stuck"},
        {"name": " Env ", "when": "file", "pattern": ".env", "tone": true},
        {"name": "Typo", "when": "stuck", "notfy": true},
        {"name": "Stuck", "on": true, "when": "stuck", "notify": true},
        {"name": "env", "when": "stuck"},
    ]));
    let told = [
        "agents.alert_rules[2]: may only hold: name, on, when, tone, notify",
        "agents.alert_rules[4]: has the name of another one",
    ];
    assert_eq!(problems(&list), told);
    let active = active(&list, None);
    let shown: Vec<_> = (active.iter())
        .map(|r| (r.name.as_str(), r.tone, r.notify))
        .collect();
    assert_eq!(shown, [("Env", true, false), ("Stuck", false, true)]);
}

#[test]
fn what_is_wrong_with_a_rule_is_said_without_what_it_looks_for() {
    let named = |mut rule: Value| {
        rule["name"] = "R".into();
        rule
    };
    let when = "needs a `when`: \"file\", \"command\", \"context\", \"failures\" or \"stuck\"";
    let percent = "needs a `percent` from 10 to 99";
    let count = "needs a `count` from 2 to 50";
    let long = |n| "é".repeat(n);
    let wrong = [
        (json!(3), "is not an object"),
        (json!({"when": "stuck"}), "needs a `name`"),
        (json!({"name": " ", "when": "stuck"}), "needs a `name`"),
        (
            json!({"name": long(61), "when": "stuck"}),
            "`name` must be at most 60 characters",
        ),
        (
            json!({"name": "a\u{202E}b", "when": "stuck"}),
            "`name` must not hold control or invisible characters",
        ),
        (named(json!({})), when),
        (named(json!({"when": "soon"})), when),
        (named(json!({"when": "file"})), "needs a `pattern`"),
        (
            named(json!({"when": "file", "pattern": "../SECRET"})),
            "`pattern` must not hold `..`",
        ),
        (named(json!({"when": "command"})), "needs a `text`"),
        (
            named(json!({"when": "command", "text": long(201)})),
            "`text` must be at most 200 characters",
        ),
        (named(json!({"when": "context", "percent": 9})), percent),
        (named(json!({"when": "context", "percent": 100})), percent),
        (named(json!({"when": "failures", "count": 1})), count),
        (named(json!({"when": "failures", "count": 51})), count),
        (named(json!({"when": "failures", "count": "5"})), count),
        (
            named(json!({"when": "file", "pattern": "a", "text": "SECRET"})),
            "may only hold: name, on, when, tone, notify, pattern",
        ),
        (
            named(json!({"when": "stuck", "on": "SECRET"})),
            "`on` must be true or false",
        ),
        (
            named(json!({"when": "stuck", "tone": 1})),
            "`tone` must be true or false",
        ),
        (
            named(json!({"when": "stuck", "notify": null})),
            "`notify` must be true or false",
        ),
    ];
    for (rule, problem) in wrong {
        let list = rules(json!([rule]));
        let told = [format!("agents.alert_rules[0]: {problem}")];
        assert_eq!(problems(&list), told, "{rule}");
        assert_eq!(active(&list, None), [], "{rule}");
        let refused = Err(format!("The alert rule {problem}"));
        assert_eq!(check(&list, &AlertRules::default()), refused);
    }
    // As long, and as far, as each may be.
    let most = json!([
        {"name": long(60), "when": "command", "text": long(200)},
        {"name": "a", "when": "context", "percent": 10},
        {"name": "b", "when": "context", "percent": 99},
        {"name": "c", "when": "failures", "count": 2},
        {"name": "d", "when": "failures", "count": 50},
    ]);
    assert_eq!(on(most).len(), 5);
}

#[test]
fn a_list_too_long_or_no_list_at_all_is_told_once() {
    let many = |n: usize| {
        let one = |i| json!({"name": format!("r{i}"), "when": "stuck"});
        rules((0..n).map(one).collect())
    };
    assert_eq!(problems(&many(RULES)), NONE);
    let over = ["agents.alert_rules: more than 32 rules, the rest are skipped"];
    assert_eq!(problems(&many(RULES + 1)), over);
    assert_eq!(active(&many(RULES + 9), None).len(), RULES);
    let text = rules(json!("all of them"));
    let no_list = "agents.alert_rules: it is not a list of rules";
    assert_eq!(problems(&text), [no_list]);
    assert_eq!(active(&text, None), []);
    // Saved: what was there may stay, or shrink; nothing wrong comes in.
    assert_eq!(check(&text, &text), Ok(()));
    assert_eq!(check(&text, &many(1)), Err(no_list.to_owned()));
    assert_eq!(check(&many(1), &text), Ok(()));
    assert_eq!(check(&many(RULES), &many(1)), Ok(()));
    let most = Err("There can be at most 32 alert rules".to_owned());
    assert_eq!(check(&many(RULES + 1), &many(RULES)), most);
    assert_eq!(check(&many(RULES + 1), &many(RULES + 1)), Ok(()));
    assert_eq!(check(&many(RULES + 1), &many(RULES + 2)), Ok(()));
}

#[test]
fn a_rule_already_wrong_in_the_file_never_keeps_the_others_from_being_saved() {
    let bad = json!({"name": "Bad", "when": "file"});
    let good = json!({"name": "Good", "when": "stuck"});
    let was = rules(json!([bad]));
    assert_eq!(check(&rules(json!([good, bad])), &was), Ok(()));
    assert_eq!(check(&rules(json!([])), &was), Ok(()));
    let copied = Err("The alert rule needs a `pattern`".to_owned());
    assert_eq!(check(&rules(json!([bad, bad])), &was), copied);
    // A copy of a good one has its name: refused, not kept to be skipped.
    let copied = Err("The alert rule has the name of another one".to_owned());
    let was = rules(json!([good]));
    assert_eq!(check(&rules(json!([good, good])), &was), copied);
    // Nor may another take the name of one after it, which would then be the one skipped.
    let other = json!({"name": "Other", "when": "stuck"});
    let taken = json!({"name": "good", "when": "stuck"});
    let was = rules(json!([other, good]));
    assert_eq!(check(&rules(json!([taken, good])), &was), copied);
    // One past the most, never read, may come into reach by removing another.
    let mut long: Vec<Value> = (0..RULES)
        .map(|i| json!({"name": format!("r{i}"), "when": "stuck"}))
        .collect();
    long.push(bad);
    let was = rules(json!(long));
    assert_eq!(check(&rules(json!(long[1..])), &was), Ok(()));
}

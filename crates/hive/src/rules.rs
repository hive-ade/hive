//! The user's own alert rules (37.9): what an agent does, or its state, that they asked to be told
//! of. Hive only watches: a rule never stops, answers or delays a call (#52), and a file or
//! a command is looked at when the agent asks for it, whether or not it is then allowed.
//!
//! What matched is never kept, sent or logged: an alert is its rule's name and its agent.
//!
//! The rules are `agents.alert_rules` of the settings, which the user may write by hand: a bad one is
//! skipped and listed ([`problems`]), never a refused file. Pure logic: the caller gives the clock.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

use hive_protocol::{AgentEvent, AlertRules, EventKind, Stuck};
use serde_json::{Map, Value};

use crate::adapter::invisible;
use crate::glob::{self, Glob};

/// The most rules read; the rest are skipped.
pub const RULES: usize = 32;
/// Longest name of a rule, in characters.
const MAX_NAME: usize = 60;
/// Longest file pattern or command text, in characters.
const MAX_TEXT: usize = 200;
/// A rule alerts of one agent at most once in this long.
pub const AGAIN: Duration = Duration::from_secs(60);
/// The most alerts with a tone or an OS notification in [`AGAIN`], of every agent and rule: the
/// others are rows of the bell alone.
pub const LOUD: usize = 10;
/// How far under its percentage the context goes, in points, before a rule may alert again.
const REARM: u64 = 5;

/// A rule that is on and in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    /// The user's name for it, no other rule's: the only thing an alert says of it.
    pub name: String,
    when: When,
    pub tone: bool,
    pub notify: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum When {
    /// The agent wants to read or change a file that matches.
    File(Glob),
    /// The agent wants to run a command that contains this ([`words`]).
    Command(String),
    /// Its context goes above this percentage of its window.
    Context(u64),
    /// This many calls failed one after the other, of the agent or of one subagent.
    Failures(u32),
    /// It, or a subagent, begins to look stuck (37.6).
    Stuck,
}

/// The rules that are on, in the user's order; `home` is what a pattern's `~/` stands for.
pub fn active(rules: &AlertRules, home: Option<&Path>) -> Vec<Rule> {
    let read = read(rules, home).into_iter();
    read.filter_map(|(_, rule)| rule.ok().flatten()).collect()
}

/// What is wrong with the rules, a line for each one skipped, by its place in the list:
/// `agents.alert_rules[2]: …`. Never what a rule looks for.
pub fn problems(rules: &AlertRules) -> Vec<String> {
    let mut problems = Vec::new();
    match rules.0.as_array().map(Vec::len) {
        None => problems.push("agents.alert_rules: it is not a list of rules".to_owned()),
        Some(n) if n > RULES => problems.push(format!(
            "agents.alert_rules: more than {RULES} rules, the rest are skipped"
        )),
        Some(_) => {}
    }
    let read = read(rules, None).into_iter();
    problems.extend(read.filter_map(|(at, rule)| Some(format!("{at}: {}", rule.err()?))));
    problems
}

/// Whether `next` may replace `now`: a new or changed rule must be in order, and one that already
/// was wrong may stay as the user wrote it.
pub fn check(next: &AlertRules, now: &AlertRules) -> Result<(), String> {
    let list = |rules: &AlertRules| rules.0.as_array().cloned();
    let Some(new) = list(next) else {
        // Left as it was, or something no rule can be read from.
        let same = next == now;
        return same.then_some(()).ok_or_else(|| problems(next).concat());
    };
    let old = list(now).unwrap_or_default();
    if new.len() > RULES && new.len() > old.len() {
        return Err(format!("There can be at most {RULES} alert rules"));
    }
    // Those already wrong, or never read: not one that a change makes wrong.
    let was = read(now, None);
    let wrong = |at: usize| was.get(at).is_none_or(|(_, rule)| rule.is_err());
    let old = old.into_iter().enumerate();
    let mut known: Vec<Value> = old
        .filter_map(|(at, rule)| wrong(at).then_some(rule))
        .collect();
    for ((_, rule), written) in read(next, None).into_iter().zip(&new) {
        // Each stands for one: a copy of it is new.
        let at = known.iter().position(|rule| rule == written);
        let kept = at.map(|at| known.remove(at)).is_some();
        if let (Err(problem), false) = (rule, kept) {
            return Err(format!("The alert rule {problem}"));
        }
    }
    Ok(())
}

/// Each of the first [`RULES`] rules, by its place: `None` when it is off, else why it is skipped.
fn read(rules: &AlertRules, home: Option<&Path>) -> Vec<(String, Result<Option<Rule>, String>)> {
    let mut names = HashSet::new();
    let list = rules.0.as_array().into_iter().flatten().take(RULES);
    let read = list.enumerate().map(|(i, value)| {
        let rule = rule(value, home).and_then(|(on, rule)| {
            if !names.insert(rule.name.to_lowercase()) {
                return Err("has the name of another one".to_owned());
            }
            Ok(on.then_some(rule))
        });
        (format!("agents.alert_rules[{i}]"), rule)
    });
    read.collect()
}

/// One rule as written, and whether it is on.
fn rule(value: &Value, home: Option<&Path>) -> Result<(bool, Rule), String> {
    let map = value.as_object().ok_or("is not an object")?;
    let name = text(map, "name", MAX_NAME)?.trim().to_owned();
    let kind = map.get("when").and_then(Value::as_str);
    let (key, when) = match kind {
        Some("file") => {
            let pattern = text(map, "pattern", MAX_TEXT)?.trim();
            let glob = Glob::new(pattern, home).map_err(|why| format!("`pattern` {why}"))?;
            (Some("pattern"), When::File(glob))
        }
        Some("command") => {
            let part = words(text(map, "text", MAX_TEXT)?);
            (Some("text"), When::Command(part))
        }
        Some("context") => {
            let percent = number(map, "percent", 10, 99)?;
            (Some("percent"), When::Context(percent))
        }
        Some("failures") => {
            let count = number(map, "count", 2, 50)?;
            (Some("count"), When::Failures(count as u32))
        }
        Some("stuck") => (None, When::Stuck),
        _ => {
            return Err(
                "needs a `when`: \"file\", \"command\", \"context\", \"failures\" or \"stuck\""
                    .to_owned(),
            );
        }
    };
    // A word spelled wrong would leave out what the user asked for without a word.
    let mut known = vec!["name", "on", "when", "tone", "notify"];
    known.extend(key);
    if map.keys().any(|k| !known.contains(&k.as_str())) {
        return Err(format!("may only hold: {}", known.join(", ")));
    }
    let on = flag(map, "on", true)?;
    let rule = Rule {
        name,
        when,
        tone: flag(map, "tone", false)?,
        notify: flag(map, "notify", false)?,
    };
    Ok((on, rule))
}

/// The text `key`: something to show, at most `most` characters, none that hides or reorders it.
fn text<'a>(map: &'a Map<String, Value>, key: &str, most: usize) -> Result<&'a str, String> {
    let text = map.get(key).and_then(Value::as_str).unwrap_or("");
    if text.trim().is_empty() {
        Err(format!("needs a `{key}`"))
    } else if text.chars().count() > most {
        Err(format!("`{key}` must be at most {most} characters"))
    } else if text.chars().any(invisible) {
        Err(format!(
            "`{key}` must not hold control or invisible characters"
        ))
    } else {
        Ok(text)
    }
}

fn number(map: &Map<String, Value>, key: &str, min: u64, max: u64) -> Result<u64, String> {
    let number = map.get(key).and_then(Value::as_u64);
    number
        .filter(|n| (min..=max).contains(n))
        .ok_or_else(|| format!("needs a `{key}` from {min} to {max}"))
}

fn flag(map: &Map<String, Value>, key: &str, default: bool) -> Result<bool, String> {
    match map.get(key) {
        None => Ok(default),
        Some(value) => (value.as_bool()).ok_or_else(|| format!("`{key}` must be true or false")),
    }
}

/// A command line as rules read it: one blank between its words, a line that goes on in the next
/// one joined to it.
fn words(line: &str) -> String {
    let line = line.replace("\\\n", " ");
    let words: Vec<&str> = line.split_whitespace().collect();
    words.join(" ")
}

/// What an event says of the agent it is about, for its rules.
#[derive(Debug, Clone, Copy)]
pub struct Seen<'a> {
    pub event: &'a AgentEvent,
    /// The folders its patterns with a `/` are read from: its worktree, its subagent's.
    pub folders: &'a [String],
    /// The start of the call it ends was seen, and its file with it.
    pub began: bool,
}

/// What one agent did that its rules look back at. Bounded by the rules and by its live subagents.
#[derive(Debug, Default)]
pub struct Watch {
    /// The session began before Hive saw it: its first context is no news.
    pub resumed: bool,
    /// It was looked at already ([`Watch::look`]).
    looked: bool,
    /// The calls that failed one after the other, of the agent itself (`None`) and its subagents.
    failures: HashMap<Option<String>, u32>,
    /// Those that looked stuck when last looked at.
    stuck: HashSet<Option<String>>,
    /// Whether the context was above each percentage a rule names.
    above: HashMap<u64, bool>,
    /// When each rule last alerted, by its name.
    alerted: HashMap<String, Instant>,
}

impl Watch {
    /// The rules that an event meets, at `now`.
    pub fn event(&mut self, rules: &[Rule], seen: Seen<'_>, now: Instant) -> Vec<Rule> {
        let raw = &seen.event.raw;
        let who = seen.event.subagent.as_ref().map(|sub| sub.id.clone());
        let mut file = None;
        let mut command = None;
        let mut failed = None;
        match &seen.event.kind {
            EventKind::ToolStarted { tool: Some(tool) } => {
                let input = raw.get("tool_input");
                file = input.filter(|_| touches(tool)).and_then(|input| {
                    let path = input
                        .get("file_path")
                        .or_else(|| input.get("notebook_path"));
                    path?.as_str()
                });
                command = crate::fingerprint::shell(tool, input);
            }
            EventKind::ToolFinished { .. } => {
                self.failures.remove(&who);
                // A call too large to be read when it began (a long new file) names its file now.
                let edit = raw.pointer("/hive_edit/file").filter(|_| !seen.began);
                file = edit.and_then(Value::as_str);
            }
            EventKind::ToolFailed { .. } if raw.get("is_interrupt") != Some(&Value::Bool(true)) => {
                let count = self.failures.entry(who).or_default();
                *count = count.saturating_add(1);
                failed = Some(*count);
            }
            _ => {}
        }
        let file = file.and_then(|file| glob::plain(file, seen.event.cwd.as_deref()));
        let commands = rules.iter().any(|r| matches!(r.when, When::Command(_)));
        let command = command.filter(|_| commands).map(words);
        let met = rules.iter().filter(|rule| match &rule.when {
            When::File(glob) => (file.as_ref()).is_some_and(|f| glob.matches(f, seen.folders)),
            When::Command(part) => command.as_ref().is_some_and(|c| c.contains(part)),
            When::Failures(count) => failed == Some(*count),
            When::Context(_) | When::Stuck => false,
        });
        self.due(met, now)
    }

    /// The rules its context, `used` of `window` tokens (none known yet: `None`), and those of it
    /// that look `stuck` meet, at `now`. Only what changed since the last look is news.
    pub fn look(
        &mut self,
        rules: &[Rule],
        context: Option<(u64, u64)>,
        stuck: &HashMap<Option<String>, Stuck>,
        now: Instant,
    ) -> Vec<Rule> {
        let began = stuck.keys().any(|who| !self.stuck.contains(who));
        self.stuck = stuck.keys().cloned().collect();
        let percents: HashSet<u64> = (rules.iter())
            .filter_map(|rule| match rule.when {
                When::Context(percent) => Some(percent),
                _ => None,
            })
            .collect();
        self.above.retain(|percent, _| percents.contains(percent));
        // The first context of a session that began with nothing was all used under the rules.
        let fresh = !self.looked && !self.resumed;
        self.looked = true;
        let mut crossed = HashSet::new();
        // Nothing used yet, but of a session that has a past nobody told how much.
        if let Some((used, window)) = context.or_else(|| (!self.resumed).then_some((0, 1))) {
            let over = |percent: u64| used.saturating_mul(100) > window.saturating_mul(percent);
            for percent in percents {
                let above = self.above.entry(percent);
                let above = above.or_insert_with(|| !fresh && over(percent));
                if over(percent) && !*above {
                    *above = true;
                    crossed.insert(percent);
                }
                *above &= over(percent - REARM);
            }
        }
        let met = rules.iter().filter(|rule| match &rule.when {
            When::Context(percent) => crossed.contains(percent),
            When::Stuck => began,
            _ => false,
        });
        self.due(met, now)
    }

    /// Forgets the failures of the subagents `live` says are gone.
    pub fn keep(&mut self, live: &dyn Fn(&str) -> bool) {
        (self.failures).retain(|who, _| who.as_deref().is_none_or(live));
    }

    /// Those of `met` that have not alerted within [`AGAIN`] of `now`, which do now.
    fn due<'a>(&mut self, met: impl Iterator<Item = &'a Rule>, now: Instant) -> Vec<Rule> {
        let recent = |at: &Instant| now.saturating_duration_since(*at) < AGAIN;
        self.alerted.retain(|_, at| recent(at));
        let met = met.filter(|rule| match self.alerted.contains_key(&rule.name) {
            true => false,
            false => self.alerted.insert(rule.name.clone(), now).is_none(),
        });
        met.cloned().collect()
    }
}

/// Whether `tool` reads or changes the one file its input names.
fn touches(tool: &str) -> bool {
    tool == "Read" || crate::stuck::edits(tool)
}

/// The loud alerts of the last [`AGAIN`], of every agent: at most [`LOUD`].
#[derive(Debug, Default)]
pub struct Loud(Vec<Instant>);

impl Loud {
    /// Whether one more may be loud at `now`, which it then is.
    pub fn take(&mut self, now: Instant) -> bool {
        self.0
            .retain(|at| now.saturating_duration_since(*at) < AGAIN);
        let room = self.0.len() < LOUD;
        if room {
            self.0.push(now);
        }
        room
    }
}

#[cfg(test)]
mod tests;

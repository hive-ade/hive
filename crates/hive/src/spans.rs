//! What each agent and each of its subagents did, and when (37.6): its turns, its tool calls, its
//! compactions and its waits for the user, from its hook events. A bounded record in memory, gone
//! with the session; never a call's input, its text or its paths. Pure logic: the caller gives
//! the clocks.
//!
//! Hook events are untrusted and come late, twice or not at all: a cancelled tool sends no end
//! and a refused one only its start, so what is still open when its turn ends is
//! [`Outcome::Unfinished`]; its own end, if it comes later, is still believed.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use hive_protocol::{AgentEvent, AgentState, EventKind, Stuck};
use serde_json::Value;

use crate::adapter::clip;
use crate::fingerprint::{Fingerprint, Key};
use crate::stuck::{REPEATS, WINDOW, edits, repeats, runs};

/// The spans kept per agent, its subagents' included: about 2000 calls with their turns and waits.
/// Past it the oldest one that ended goes, else the oldest that is no turn. An ended turn of the
/// agent's own goes after the calls in it that ended; one still open then, and a subagent's calls,
/// may have no turn ahead of them.
pub const SPANS: usize = 2500;

/// The agents with a record; past it the quietest one's is emptied, those with a call open last
/// ([`trim`]).
pub const RECORDS: usize = 64;

/// Longest subagent id kept, as `states` keeps them.
const MAX_ID: usize = 256;

/// Longest name of a tool or a subagent kept, in characters.
const MAX_NAME: usize = 64;

/// Longest duration believed.
const MAX_DURATION_MS: u64 = 7 * 24 * 3600 * 1000;

/// A moment on the three clocks, which are never compared with each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct At {
    /// `hive hook`'s stamp (`Control::Hook`): the order Claude Code sent the events in.
    pub sent_ns: u64,
    /// Wall clock, ms since the epoch.
    pub ms: u64,
    pub now: Instant,
}

impl At {
    /// The moment `ns` earlier.
    fn before(self, ns: u64) -> Self {
        Self {
            sent_ns: self.sent_ns.saturating_sub(ns),
            ms: self.ms.saturating_sub(ns / 1_000_000),
            now: (self.now.checked_sub(Duration::from_nanos(ns))).unwrap_or(self.now),
        }
    }

    /// This moment, or the one `late` was sent at when that is earlier.
    fn or_earlier(self, late: At) -> Self {
        self.before(self.sent_ns.saturating_sub(late.sent_ns))
    }
}

/// How a span ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Ok,
    Failed,
    /// The user stopped it: a turn, or a call whose failure said so (`is_interrupt`).
    Interrupted,
    /// Nothing said how: its turn ended, or went silent, with it still open.
    Unfinished,
}

/// The end of a span. An [`Outcome::Unfinished`] one's is when Hive gave up on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct End {
    pub at: At,
    pub outcome: Outcome,
}

/// A tool call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub tool: String,
    /// Claude Code's `tool_use_id`, when it is a plain one.
    pub id: Option<String>,
    /// How long the tool ran, as Claude Code says it: without its permission dialog.
    pub duration_ms: Option<u64>,
    /// It waited for the user (a permission, an MCP server's form): it did not run all along, and
    /// nothing says since when it does.
    pub asked: bool,
    /// When it asked for a permission.
    pub permission: Option<At>,
    /// Which call it is, once its start came.
    print: Option<Fingerprint>,
    /// The same one again counts as repeating ([`repeats`]).
    counts: bool,
}

/// What a span is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// A turn. A subagent's is its run, with its `name` (its teammate name, else its type). Not
    /// `prompted`: it began without a prompt (a background task woke the agent).
    Turn {
        name: Option<String>,
        prompted: bool,
    },
    Call(Call),
    Compaction,
    /// A dialog open for the user: the state it showed. No hook says that a permission was given,
    /// so until its call ends the wait goes on; then it ends when that call began to run
    /// ([`Span::ran`]), or, when its hook does not say how long it ran, stays as long as it showed.
    Waiting(AgentState),
}

/// One thing the agent, or a subagent, did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    /// Its number in the order the record knew them, from 1: never another's, so it names it.
    pub n: u64,
    /// The subagent's id; `None`: the agent itself.
    pub who: Option<String>,
    pub what: What,
    pub start: At,
    /// `None` while it goes on.
    pub end: Option<End>,
}

impl Span {
    /// When an ended call began to run, past its permission; `None` when its hook did not say how
    /// long it ran. From [`Span::start`] to here it waited.
    pub fn ran(&self) -> Option<At> {
        let (call, end) = (self.call()?, self.end?);
        Some(end.at.before(call.duration_ms? * 1_000_000))
    }

    /// Whether `at` falls in it.
    fn during(&self, at: At) -> bool {
        self.start.sent_ns <= at.sent_ns && (self.end).is_none_or(|end| at.sent_ns < end.at.sent_ns)
    }

    /// Whether this call asked for its permission while the dialog `wait`, its own, was open.
    pub fn asked_in(&self, wait: &Span) -> bool {
        let asked = self.call().and_then(|call| call.permission);
        self.who == wait.who && asked.is_some_and(|at| wait.during(at))
    }

    pub fn turn(&self) -> bool {
        matches!(self.what, What::Turn { .. })
    }

    /// No hook said how it ended: it goes on, or Hive gave up on it.
    fn unknown(&self) -> bool {
        (self.end).is_none_or(|end| end.outcome == Outcome::Unfinished)
    }

    pub fn call(&self) -> Option<&Call> {
        match &self.what {
            What::Call(call) => Some(call),
            _ => None,
        }
    }

    /// Its call, whether nothing said how it ended ([`Span::unknown`]), and that end.
    fn ending(&mut self) -> Option<(bool, &mut Option<End>, &mut Call)> {
        let unknown = self.unknown();
        match &mut self.what {
            What::Call(call) => Some((unknown, &mut self.end, call)),
            _ => None,
        }
    }

    /// Its call, while it is open.
    fn open_call(&mut self) -> Option<&mut Call> {
        match &mut self.what {
            What::Call(call) if self.end.is_none() => Some(call),
            _ => None,
        }
    }
}

/// An agent's record.
#[derive(Debug, Default)]
pub struct Spans {
    /// In the order they were known, at most [`SPANS`].
    spans: VecDeque<Span>,
    key: Key,
    /// The last event followed.
    last: Option<At>,
    /// The number of the last span known.
    made: u64,
    lost: Lost,
}

/// What the bounds took from a record (37.8), so that a view of it can say so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Lost {
    /// A turn of the agent's own.
    pub turns: bool,
    /// The latest start of a span gone, as [`At::sent_ns`].
    pub sent_ns: Option<u64>,
}

impl Spans {
    /// Every span, in the order they were known; a span whose events came out of order may start
    /// before the one ahead of it.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Span> {
        self.spans.iter()
    }

    /// What the bounds took from it.
    pub fn lost(&self) -> Lost {
        self.lost
    }

    /// The spans of the agent itself (`None`) or of a subagent.
    pub fn of(&self, who: Option<&str>) -> impl DoubleEndedIterator<Item = &Span> {
        self.iter().filter(move |span| span.who.as_deref() == who)
    }

    fn of_mut(&mut self, who: Option<&str>) -> impl DoubleEndedIterator<Item = &mut Span> {
        let spans = self.spans.iter_mut();
        spans.filter(move |span| span.who.as_deref() == who)
    }

    fn last_turn(&mut self, who: Option<&str>) -> Option<&mut Span> {
        self.of_mut(who).rev().find(|span| span.turn())
    }

    /// What goes before the ended span at `index`: when that is a turn of the agent's own, the first
    /// thing in it that ended, so that the last turn stays while a long one's calls make room.
    fn before(&self, index: usize) -> usize {
        let own = |span: &Span| span.turn() && span.who.is_none();
        if !own(&self.spans[index]) {
            return index;
        }
        let rest = self.spans.iter().enumerate().skip(index + 1);
        let mut its = rest.take_while(|(_, span)| !own(span));
        let ended = its.find(|(_, span)| span.end.is_some());
        ended.map_or(index, |(index, _)| index)
    }

    fn push(&mut self, who: Option<&str>, what: What, start: At, end: Option<End>) {
        if self.spans.len() == SPANS {
            let first = |goes: fn(&Span) -> bool| self.spans.iter().position(goes);
            let ended = first(|span| span.end.is_some()).map(|index| self.before(index));
            // With none, a call: the turn under way is what tells of the others.
            let goes = ended.or_else(|| first(|span| !span.turn()));
            let gone = self.spans.remove(goes.unwrap_or(0));
            let own = |gone: &Span| gone.turn() && gone.who.is_none();
            self.lost.turns |= gone.as_ref().is_some_and(own);
            let started = gone.map(|gone| gone.start.sent_ns);
            self.lost.sent_ns = self.lost.sent_ns.max(started);
        }
        self.made += 1;
        self.spans.push_back(Span {
            n: self.made,
            who: who.map(str::to_owned),
            what,
            start,
            end,
        });
    }

    /// Follows one hook event of the agent or of one of its subagents, in any order.
    pub fn follow(&mut self, event: &AgentEvent, at: At) {
        let sub = event.subagent.as_ref();
        let who = sub.map(|sub| sub.id.as_str());
        if who.is_some_and(|id| id.len() > MAX_ID) {
            return;
        }
        self.last = Some(at);
        let name = sub.and_then(|sub| sub.teammate_name.as_ref().or(sub.agent_type.as_ref()));
        let name = name.map(|name| clip(name, MAX_NAME));
        let raw = &event.raw;
        match &event.kind {
            EventKind::PromptSubmitted => self.prompted(who, name, at),
            EventKind::SubagentStarted if who.is_some() => {
                self.begin(who, name, at);
            }
            EventKind::ToolStarted { tool: Some(tool) } => {
                let over = !self.begin(who, name, at);
                self.started(who, tool, raw, at, over);
            }
            EventKind::ToolFinished { tool: Some(tool) } => {
                self.finished(who, tool, raw, at, Outcome::Ok);
            }
            EventKind::ToolFailed { tool: Some(tool) } => {
                let stopped = raw.get("is_interrupt") == Some(&Value::Bool(true));
                let outcome = if stopped {
                    Outcome::Interrupted
                } else {
                    Outcome::Failed
                };
                self.finished(who, tool, raw, at, outcome);
            }
            EventKind::PermissionRequested { tool: Some(tool) } => {
                self.asked(who, tool, raw.get("tool_input"), at);
            }
            // It names its server, not its call.
            EventKind::ElicitationRequested => {
                for call in self.of_mut(who).filter_map(Span::open_call) {
                    call.asked |= call.tool.starts_with("mcp__");
                }
            }
            EventKind::CompactStarted => self.compacting(who, at),
            EventKind::CompactFinished => self.compacted(who, at),
            EventKind::TurnFinished => self.ended(who, at, Outcome::Ok),
            EventKind::TurnFailed { .. } => self.ended(who, at, Outcome::Failed),
            // Without its id it names nobody.
            EventKind::SubagentStopped | EventKind::TeammateIdled if who.is_some() => {
                self.ended(who, at, Outcome::Ok);
            }
            EventKind::SessionEnded { .. } => self.ended(who, at, Outcome::Unfinished),
            _ => {}
        }
    }

    /// Whether the call of `who` that `raw` names has had its start, with its input.
    pub fn began(&self, who: Option<&str>, raw: &Value) -> bool {
        let id = id(raw);
        let its = |call: &Call| call.id == id && call.print.is_some();
        id.is_some() && self.of(who).filter_map(Span::call).any(its)
    }

    /// Whether an event sent at `at` came after the end of its own turn.
    fn late(&self, who: Option<&str>, at: At) -> bool {
        let turns = self.of(who).filter(|span| span.turn());
        (turns.filter_map(|turn| turn.end)).any(|end| end.at.sent_ns > at.sent_ns)
    }

    /// A prompt begins a turn; the one before it, if its end never came, is over.
    fn prompted(&mut self, who: Option<&str>, name: Option<String>, at: At) {
        if self.late(who, at) {
            return;
        }
        let what = What::Turn {
            name,
            prompted: true,
        };
        if let Some(turn) = self.last_turn(who)
            && turn.end.is_none()
            && turn.start.sent_ns >= at.sent_ns
        {
            // Its first call came first, or it came twice.
            turn.start = turn.start.or_earlier(at);
            turn.what = what;
            return;
        }
        self.close(who, at, Outcome::Unfinished);
        self.push(who, what, at, None);
    }

    /// The turn of an event is open: the last one (again, when only its silence ended it), or a
    /// new one no prompt began. False when the event came after the end of its turn.
    fn begin(&mut self, who: Option<&str>, name: Option<String>, at: At) -> bool {
        if self.late(who, at) {
            return false;
        }
        if let Some(turn) = self.last_turn(who).filter(|turn| turn.unknown()) {
            turn.end = None;
            turn.start = turn.start.or_earlier(at);
            return true;
        }
        let prompted = false;
        self.push(who, What::Turn { name, prompted }, at, None);
        true
    }

    /// A call begins; one whose turn is `over` is unfinished until its own end comes.
    fn started(&mut self, who: Option<&str>, tool: &str, raw: &Value, at: At, over: bool) {
        let input = raw.get("tool_input");
        let (print, counts) = (Some(self.key.of(tool, input)), repeats(tool, input));
        let id = id(raw);
        for span in self.of_mut(who) {
            if let What::Call(known) = &mut span.what
                && id.is_some()
                && known.id == id
            {
                // Its end came first, or it came twice.
                (known.print, known.counts) = (print, counts);
                span.start = span.start.or_earlier(at);
                return;
            }
        }
        let call = Call {
            tool: clip(tool, MAX_NAME),
            id,
            duration_ms: None,
            asked: false,
            permission: None,
            print,
            counts,
        };
        let outcome = Outcome::Unfinished;
        let end = over.then_some(End { at, outcome });
        self.push(who, What::Call(call), at, end);
    }

    /// The end of a call: the one of its id, else the last one of its tool still open when one of
    /// the two has no id, else one whose start never came (yet).
    fn finished(&mut self, who: Option<&str>, tool: &str, raw: &Value, at: At, outcome: Outcome) {
        let (id, duration_ms) = (id(raw), duration(raw));
        let tool = clip(tool, MAX_NAME);
        let end = Some(End { at, outcome });
        let same = |call: &Call| id.is_some() && call.id == id;
        let alike = |call: &Call| call.tool == tool && (id.is_none() || call.id.is_none());
        let named = self.of(who).filter_map(Span::call).any(same);
        let its = |(_, end, call): &(bool, &mut Option<End>, &mut Call)| {
            if named {
                same(call)
            } else {
                end.is_none() && alike(call)
            }
        };
        let calls = self.of_mut(who).rev();
        let found = calls.filter_map(Span::ending).find(its);
        if let Some((unknown, known, call)) = found {
            // An end that comes twice changes nothing.
            if unknown {
                *known = end;
                call.duration_ms = duration_ms;
                if let Some(asked) = call.permission {
                    self.permitted(who, asked);
                }
            }
            return;
        }
        let call = Call {
            tool,
            id,
            duration_ms,
            asked: false,
            permission: None,
            print: None,
            counts: false,
        };
        let start = at.before(duration_ms.unwrap_or(0) * 1_000_000);
        self.push(who, What::Call(call), start, end);
    }

    /// A call asks for a permission. The event has no id: it is the open call with this input,
    /// else the last open one of the tool.
    fn asked(&mut self, who: Option<&str>, tool: &str, input: Option<&Value>, at: At) {
        let print = Some(self.key.of(tool, input));
        let tool = clip(tool, MAX_NAME);
        let open = self.of_mut(who).filter_map(Span::open_call);
        let call = open
            .filter(|call| !call.asked && call.tool == tool)
            .max_by_key(|call| call.print == print);
        if let Some(call) = call {
            call.asked = true;
            call.permission = Some(at);
        }
    }

    /// A call that asked for a permission at `asked` ended: the wait it asked in ends when the last
    /// of the calls that did so began to run. Not while one of them has not ended, or did not say
    /// how long it ran.
    fn permitted(&mut self, who: Option<&str>, asked: At) {
        let permission = What::Waiting(AgentState::WaitingPermission);
        let its = |span: &Span| {
            span.who.as_deref() == who && span.what == permission && span.during(asked)
        };
        let Some(index) = self.spans.iter().rposition(its) else {
            return;
        };
        let wait = &self.spans[index];
        let calls = self.iter().filter(|span| span.asked_in(wait));
        let Some(ran) = calls.map(Span::ran).collect::<Option<Vec<At>>>() else {
            return;
        };
        let given = ran.into_iter().fold(wait.start, |last, ran| {
            if ran.sent_ns > last.sent_ns {
                ran
            } else {
                last
            }
        });
        let wait = &mut self.spans[index];
        if (wait.end).is_none_or(|end| end.at.sent_ns > given.sent_ns) {
            let outcome = Outcome::Ok;
            wait.end = Some(End { at: given, outcome });
        }
    }

    fn last_compaction(&mut self, who: Option<&str>) -> Option<&mut Span> {
        let mut spans = self.of_mut(who).rev();
        spans.find(|span| span.what == What::Compaction)
    }

    fn compacting(&mut self, who: Option<&str>, at: At) {
        // Its end came first, or it came twice.
        let known = |span: &&mut Span| span.end.is_none_or(|end| end.at.sent_ns > at.sent_ns);
        if let Some(span) = self.last_compaction(who).filter(known) {
            span.start = span.start.or_earlier(at);
            return;
        }
        self.push(who, What::Compaction, at, None);
    }

    fn compacted(&mut self, who: Option<&str>, at: At) {
        let outcome = Outcome::Ok;
        let end = Some(End { at, outcome });
        let open = |span: &&mut Span| span.end.is_none();
        if let Some(span) = self.last_compaction(who).filter(open) {
            span.end = end;
            return;
        }
        self.push(who, What::Compaction, at, end);
    }

    /// The turn of `who` ended, as its hook says, even one that Hive had given up on.
    fn ended(&mut self, who: Option<&str>, at: At, outcome: Outcome) {
        // Not the end of the turn before it, come late.
        let its = |turn: &&mut Span| turn.unknown() && turn.start.sent_ns <= at.sent_ns;
        if let Some(turn) = self.last_turn(who).filter(its) {
            turn.end = None;
            self.close(who, at, outcome);
        }
    }

    /// The turn of `who` is over with no hook that says so: the user interrupted it, or it went
    /// silent ([`Outcome::Unfinished`]).
    pub fn cut(&mut self, who: Option<&str>, outcome: Outcome, ms: u64, now: Instant) {
        let at = self.after(ms, now);
        self.close(who, at, outcome);
    }

    /// A moment no event tells of: after every one that came.
    fn after(&self, ms: u64, now: Instant) -> At {
        let sent_ns = self.last.map_or(0, |last| last.sent_ns);
        At { sent_ns, ms, now }
    }

    /// Closes what `who` has open: its turn with `outcome`, the rest unfinished.
    fn close(&mut self, who: Option<&str>, at: At, outcome: Outcome) {
        for span in self.of_mut(who).filter(|span| span.end.is_none()) {
            let outcome = if span.turn() {
                outcome
            } else {
                Outcome::Unfinished
            };
            span.end = Some(End { at, outcome });
        }
    }

    /// The dialogs open now, each with whose it is: a wait begins with its dialog and ends when
    /// that one leaves it.
    pub fn waits(&mut self, dialogs: &[(Option<&str>, AgentState)], ms: u64, now: Instant) {
        let at = self.after(ms, now);
        let mut known = Vec::new();
        for span in self.spans.iter_mut().filter(|span| span.end.is_none()) {
            if let What::Waiting(state) = span.what {
                let wait = (span.who.as_deref(), state);
                let still = dialogs.iter().find(|dialog| **dialog == wait);
                known.extend(still);
                if still.is_none() {
                    let outcome = Outcome::Ok;
                    span.end = Some(End { at, outcome });
                }
            }
        }
        for dialog in dialogs.iter().filter(|dialog| !known.contains(dialog)) {
            self.push(dialog.0, What::Waiting(dialog.1), at, None);
        }
    }

    /// Why `who` looks stuck, if it does, in its open turn:
    /// - **long**: a call that did not wait for the user is open, and no call of the turn began or
    ///   ended within `long`: a refused call sends no end, so it stays open while the agent goes
    ///   on. The last one begun, when several are open; none while one of them is a wait (a
    ///   subagent), which may be all that goes on.
    /// - **repeating**: one call was made [`REPEATS`] times or more in the last [`WINDOW`]. A
    ///   command counts since the last file edit that worked: to edit and test again is no loop.
    pub fn stuck(&self, who: Option<&str>, long: Duration, now: Instant) -> Option<Stuck> {
        // Newest first, back to where the turn began.
        let mut calls = Vec::new();
        let mut turn = None;
        for span in self.of(who).rev() {
            match &span.what {
                What::Turn { .. } => {
                    turn = Some(span);
                    break;
                }
                What::Call(call) => calls.push((span, call)),
                _ => {}
            }
        }
        turn.filter(|turn| turn.end.is_none())?;

        let ago = |at: At| now.saturating_duration_since(at.now);
        let still = calls.iter().all(|(span, _)| {
            ago(span.start) >= long && span.end.is_none_or(|end| ago(end.at) >= long)
        });
        let mut open = (calls.iter()).filter(|(span, _)| span.end.is_none());
        let waits = open.clone().any(|(_, call)| !runs(&call.tool));
        let running = (open.next()).filter(|(_, call)| still && !waits && !call.asked);
        if let Some((span, call)) = running {
            return Some(Stuck::Long {
                tool: call.tool.clone(),
                since_ms: span.start.ms,
            });
        }

        let edited = calls.iter().filter(|(_, call)| edits(&call.tool));
        let edited = edited.filter_map(|(span, _)| span.end);
        let edited = edited.filter(|end| end.outcome == Outcome::Ok);
        let edited = edited.map(|end| end.at.sent_ns).max();
        let since = |span: &Span, call: &Call| {
            call.counts && (edits(&call.tool) || Some(span.start.sent_ns) > edited)
        };

        let mut counts: HashMap<Option<Fingerprint>, u32> = HashMap::new();
        let mut most = (0, "");
        let recent = calls.iter().filter(|(span, _)| ago(span.start) < WINDOW);
        for (_, call) in recent.filter(|(span, call)| since(span, call)) {
            let times = counts.entry(call.print).or_default();
            *times += 1;
            if *times > most.0 {
                most = (*times, &call.tool);
            }
        }
        let (times, tool) = most;
        (times as usize >= REPEATS).then(|| Stuck::Repeating {
            tool: tool.to_owned(),
            times,
            secs: WINDOW.as_secs() as u32,
        })
    }
}

/// Empties the records past [`RECORDS`], and gives their memory back: those with no call open
/// first, the ones whose last event is the oldest first.
pub fn trim<'a>(records: impl Iterator<Item = &'a mut Spans>) {
    let mut kept: Vec<&mut Spans> = records.filter(|r| !r.spans.is_empty()).collect();
    let runs = |span: &Span| span.end.is_none() && span.call().is_some();
    kept.sort_by_key(|record| {
        let last = record.last.map(|last| last.now);
        std::cmp::Reverse((record.iter().any(runs), last))
    });
    for record in kept.into_iter().skip(RECORDS) {
        record.spans = VecDeque::new();
        let sent_ns = record.last.map(|last| last.sent_ns);
        record.lost = Lost {
            turns: true,
            sent_ns,
        };
    }
}

/// A payload's `tool_use_id`, when it is a plain id.
fn id(raw: &Value) -> Option<String> {
    let id = (raw.get("tool_use_id")).filter(|id| crate::slim::plain_id(id))?;
    id.as_str().map(str::to_owned)
}

/// A payload's `duration_ms`, when it can be one.
pub fn duration(raw: &Value) -> Option<u64> {
    let ms = raw.get("duration_ms")?.as_u64()?;
    (ms <= MAX_DURATION_MS).then_some(ms)
}

#[cfg(test)]
mod tests;

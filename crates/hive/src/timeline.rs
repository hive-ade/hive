//! An agent's turns as lanes (37.8): from its record ([`crate::spans`]), which tools, subagents,
//! compactions and dialogs filled each turn, when, and for how long. Pure: the caller gives the
//! clock.
//!
//! - **Time** is the wall clock's; the hooks' stamps only order what happened.
//! - **A total** counts overlapping things once, so an agent's own is never more than its turn. What
//!   ended with nobody saying when ([`BarState::Unfinished`]) is in none.
//! - **A call** counts while it ran: its own `duration_ms` back from its end, else from the end
//!   of the dialogs it waited in, so the time spent waiting for the user is counted once. No hook
//!   tells when a permission was given, so in between the two are only bounds ([`Bar::unsure`]).
//! - **A subagent** is in the turn it started in, and may outlive it. What the agent did between
//!   two turns (a `/compact` typed by the user) is in none.

use std::collections::HashMap;

use hive_protocol::{
    AgentState, Bar, BarState, Lane, LaneKind, Timeline, TimelineTurn, Total, TurnLanes,
};

use crate::spans::{End, Lost, Outcome, Span, Spans, What};

/// The timeline of `record` at `at_ms` (wall clock), showing its turn `wanted` ([`Span::n`]), or
/// the newest.
pub fn timeline(record: &Spans, wanted: Option<u64>, at_ms: u64) -> Timeline {
    let turns = turns(record);
    let lost = record.lost();
    let shown = match wanted {
        Some(n) => turns.iter().find(|turn| turn.own.n == n),
        None => turns.last(),
    };
    Timeline {
        at_ms,
        shown: shown.map(|turn| turn.lanes(at_ms, lost)),
        turns: turns.iter().rev().map(|turn| turn.told(at_ms)).collect(),
        earlier: lost.turns,
    }
}

/// A turn of the agent's own, and what is in it.
struct Turn<'a> {
    own: &'a Span,
    prompted: bool,
    /// By start.
    spans: Vec<&'a Span>,
}

/// The turns of `record`, the oldest first. A span whose turn is no longer kept is in none.
fn turns(record: &Spans) -> Vec<Turn<'_>> {
    let mut spans: Vec<&Span> = record.iter().collect();
    // A stable sort: a turn stays ahead of the call that began it.
    spans.sort_by_key(|span| span.start.sent_ns);
    let mut turns: Vec<Turn> = Vec::new();
    // The turn each subagent's last run started in, if that is kept.
    let mut runs: HashMap<&str, Option<usize>> = HashMap::new();
    for span in spans {
        let last = turns.len().checked_sub(1);
        let its = match (span.who.as_deref(), &span.what) {
            (None, What::Turn { prompted, .. }) => {
                turns.push(Turn {
                    own: span,
                    prompted: *prompted,
                    spans: Vec::new(),
                });
                continue;
            }
            (None, _) => last.filter(|&turn| {
                let end = turns[turn].own.end;
                end.is_none_or(|end| span.start.sent_ns <= end.at.sent_ns)
            }),
            (Some(id), What::Turn { .. }) => {
                runs.insert(id, last);
                last
            }
            (Some(id), _) => runs.get(id).copied().unwrap_or(last),
        };
        if let Some(turn) = its {
            turns[turn].spans.push(span);
        }
    }
    turns
}

/// What a lane is of.
#[derive(PartialEq, Eq, Hash)]
enum Key<'a> {
    Tool(&'a str),
    Subagent(&'a str),
    Other(LaneKind),
}

/// A dialog's time, its end `None` while it is open.
type Wait = (u64, Option<u64>);

/// When the next of its own thing began that shows a bar was over, and, of a dialog, whether how
/// long it took is not known.
type Known = (Option<u64>, bool);

/// A turn's own clock: ms from its start.
#[derive(Clone, Copy)]
struct Clock {
    origin: u64,
    /// When the turn ended, else now.
    end: u64,
    /// It ended.
    over: bool,
    now: u64,
}

impl Clock {
    fn since(self, ms: u64) -> u64 {
        ms.saturating_sub(self.origin)
    }
}

impl Turn<'_> {
    fn clock(&self, at_ms: u64) -> Clock {
        let origin = self.own.start.ms;
        let end = self.own.end.map(|end| end.at.ms);
        Clock {
            origin,
            end: end.unwrap_or(at_ms).saturating_sub(origin),
            over: end.is_some(),
            now: at_ms.saturating_sub(origin),
        }
    }

    fn told(&self, at_ms: u64) -> TimelineTurn {
        let calls = self.spans.iter().filter(|span| span.call().is_some());
        TimelineTurn {
            n: self.own.n,
            start_ms: self.own.start.ms,
            ms: self.clock(at_ms).end,
            how: how(self.own.end),
            prompted: self.prompted,
            calls: calls.count() as u32,
        }
    }

    fn lanes(&self, at_ms: u64, lost: Lost) -> TurnLanes {
        let clock = self.clock(at_ms);
        let mut names: HashMap<&str, &str> = HashMap::new();
        let mut waits: HashMap<Option<&str>, Vec<Wait>> = HashMap::new();
        for span in &self.spans {
            let who = span.who.as_deref();
            match (&span.what, who) {
                (What::Turn { name, .. }, Some(id)) => {
                    names.insert(id, name.as_deref().unwrap_or(NAMELESS));
                }
                (What::Waiting(_), _) => {
                    let end = span.end.map(|end| clock.since(end.at.ms));
                    let wait = (clock.since(span.start.ms), end);
                    waits.entry(who).or_default().push(wait);
                }
                _ => {}
            }
        }

        let mut lanes: Vec<Lane> = Vec::new();
        let mut places: HashMap<Key, usize> = HashMap::new();
        for (span, next) in self.spans.iter().zip(self.nexts(clock)) {
            let known = (next, self.unsure(span));
            let who = span.who.as_deref();
            let (key, kind, name) = match (&span.what, who) {
                (What::Call(_), Some(id)) => {
                    if let Some(&lane) = places.get(&Key::Subagent(id)) {
                        lanes[lane].calls += 1;
                    }
                    continue;
                }
                (What::Call(call), None) => {
                    let tool = call.tool.as_str();
                    (Key::Tool(tool), LaneKind::Tool, Some(tool.to_owned()))
                }
                (What::Turn { name, .. }, _) => {
                    let id = who.unwrap_or_default();
                    (Key::Subagent(id), LaneKind::Subagent, name.clone())
                }
                (What::Compaction, _) => {
                    let kind = LaneKind::Compaction;
                    (Key::Other(kind), kind, None)
                }
                (What::Waiting(state), _) => {
                    let kind = match state {
                        AgentState::WaitingPermission => LaneKind::Permission,
                        AgentState::WaitingPlan => LaneKind::Plan,
                        _ => LaneKind::Answer,
                    };
                    (Key::Other(kind), kind, None)
                }
            };
            let lane = *places.entry(key).or_insert_with(|| {
                lanes.push(Lane {
                    kind,
                    name,
                    total: Total::default(),
                    calls: 0,
                    bars: Vec::new(),
                });
                lanes.len() - 1
            });
            let lane = &mut lanes[lane];
            lane.calls += u32::from(kind == LaneKind::Tool);
            let waits = waits.get(&who).map_or(&[][..], Vec::as_slice);
            let mut bar = bar(span, known, waits, clock);
            // A tool's and a subagent's lanes say whose they are.
            if !matches!(kind, LaneKind::Tool | LaneKind::Subagent) {
                bar.by = who.map(|id| (*names.get(id).unwrap_or(&NAMELESS)).to_owned());
            }
            lane.bars.push(bar);
        }
        for lane in &mut lanes {
            lane.bars.sort_by_key(|bar| bar.start);
            lane.total = total(&lane.bars, clock.now);
        }
        let dialog = [LaneKind::Permission, LaneKind::Plan, LaneKind::Answer];
        let dialogs = lanes.iter().filter(|lane| dialog.contains(&lane.kind));
        let ends = lanes.iter().flat_map(|lane| &lane.bars);
        let ends = ends.map(|bar| bar.end.unwrap_or(clock.now));
        TurnLanes {
            n: self.own.n,
            ms: ends.fold(clock.end, u64::max),
            partial: lost.sent_ns >= Some(self.own.start.sent_ns),
            waited: total(dialogs.flat_map(|lane| &lane.bars), clock.now),
            lanes,
        }
    }

    /// For each span, when the next thing of the same one began that shows it was over: a run after
    /// a run, anything after a compaction, and a compaction after a call. A call shows nothing of
    /// another: the two may have run side by side.
    fn nexts(&self, clock: Clock) -> Vec<Option<u64>> {
        #[derive(Default)]
        struct Next {
            run: Option<u64>,
            thing: Option<u64>,
            compaction: Option<u64>,
        }
        let mut after: HashMap<Option<&str>, Next> = HashMap::new();
        let nexts = self.spans.iter().rev().map(|span| {
            let next = after.entry(span.who.as_deref()).or_default();
            let start = Some(clock.since(span.start.ms));
            match span.what {
                What::Waiting(_) => None,
                What::Turn { .. } => std::mem::replace(&mut next.run, start),
                What::Call(_) => {
                    next.thing = start;
                    next.compaction
                }
                What::Compaction => {
                    next.compaction = start;
                    std::mem::replace(&mut next.thing, start)
                }
            }
        });
        let mut nexts: Vec<_> = nexts.collect();
        nexts.reverse();
        nexts
    }

    /// Whether `span` waited for a permission for a time that is not known: until each of the calls
    /// that asked in it ended and said since when it ran.
    fn unsure(&self, span: &Span) -> bool {
        if span.what != What::Waiting(AgentState::WaitingPermission) {
            return false;
        }
        // Given at once: nobody waited.
        if (span.end).is_some_and(|end| end.at.ms == span.start.ms) {
            return false;
        }
        let asked = self.spans.iter().filter(|call| call.asked_in(span));
        let ran: Vec<bool> = asked.map(|call| call.ran().is_some()).collect();
        ran.is_empty() || ran.contains(&false)
    }
}

/// How a subagent whose hooks gave no name is called.
const NAMELESS: &str = "subagent";

/// `span` as a bar, with what else is [`Known`] of it and its own dialogs, `waits`.
fn bar(span: &Span, (next, mut unsure): Known, waits: &[Wait], clock: Clock) -> Bar {
    // The agent's own is within its turn; a subagent may outlive it.
    let (limit, over) = match span.who {
        None => (clock.end, clock.over),
        Some(_) => (clock.now, false),
    };
    let mut start = clock.since(span.start.ms);
    let mut end = span.end.map(|end| clock.since(end.at.ms));
    let mut state = how(span.end);
    if over && end.is_none() {
        (end, state) = (Some(limit), BarState::Unfinished);
    }
    match &span.what {
        // It ended with its turn, if not before: that is an answer too.
        What::Waiting(_) if end.is_some() => state = BarState::Ok,
        What::Call(call) => match span.ran() {
            Some(ran) => start = start.max(clock.since(ran.ms)),
            // Cut, it ran for no longer than since it began, its waits included.
            None if call.asked && state != BarState::Unfinished => {
                for &(from, to) in waits {
                    match (end, to) {
                        (None, None) => {
                            (end, state, unsure) = (Some(start), BarState::Asking, false);
                        }
                        (Some(end), _) if end <= from => {}
                        _ => {
                            let closed = to.unwrap_or(limit);
                            if closed > start {
                                (start, unsure) = (closed, call.permission.is_some());
                            }
                        }
                    }
                }
            }
            None => {}
        },
        _ => {}
    }
    if state == BarState::Unfinished {
        end = end.min(next.or(end));
    }
    let start = start.min(end.unwrap_or(limit)).min(limit);
    Bar {
        n: span.n,
        start,
        end: end.map(|end| end.clamp(start, limit)),
        how: state,
        by: None,
        unsure,
    }
}

fn how(end: Option<End>) -> BarState {
    match end.map(|end| end.outcome) {
        None => BarState::Running,
        Some(Outcome::Ok) => BarState::Ok,
        Some(Outcome::Failed) => BarState::Failed,
        Some(Outcome::Interrupted) => BarState::Interrupted,
        Some(Outcome::Unfinished) => BarState::Unfinished,
    }
}

/// How long `bars` took by `now`, their overlaps counted once.
fn total<'a>(bars: impl IntoIterator<Item = &'a Bar>, now: u64) -> Total {
    let known = |bar: &&Bar| !matches!(bar.how, BarState::Unfinished | BarState::Asking);
    let mut bars: Vec<&Bar> = bars.into_iter().filter(known).collect();
    bars.sort_by_key(|bar| bar.start);
    let (mut ms, mut until) = (0, 0);
    for bar in &bars {
        let end = bar.end.unwrap_or(now);
        ms += end.saturating_sub(bar.start.max(until));
        until = until.max(end);
    }
    Total {
        ms,
        running: bars.iter().any(|bar| bar.how == BarState::Running),
        unsure: bars.iter().any(|bar| bar.unsure),
    }
}

#[cfg(test)]
mod tests;

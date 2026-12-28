//! An agent's turns as lanes (37.8): from its record ([`crate::spans`]), which tools, subagents,
//! compactions and dialogs filled each turn, when, and for how long. Pure: the caller gives the
//! clock.
//!
//! - **Time** is the wall clock's; the hooks' stamps only order what happened.
//! - **A total** counts overlapping things once, so an agent's own is never more than its turn. What
//!   ended with nobody saying when ([`BarState::Unfinished`]) is in none.
//! - **A call** counts while it ran: its own `duration_ms` back from its end. No hook tells when a
//!   permission was given, so one that asked for it and did not say that has no time.
//! - **A dialog** a call asked in lasted until that call ran. The record's own end of it is only when
//!   the agent did anything at all, which may be another call while the user has not answered: it
//!   bounds the wait only when the call, or its turn, ended with it ([`Bar::unsure`]).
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

    /// The latest `span` can go on to, and whether it is over: the agent's own is within its turn,
    /// a subagent may outlive it.
    fn limit(self, span: &Span) -> (u64, bool) {
        match span.who {
            None => (self.end, self.over),
            Some(_) => (self.now, false),
        }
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
        for span in &self.spans {
            if let (What::Turn { name, .. }, Some(id)) = (&span.what, span.who.as_deref()) {
                names.insert(id, name.as_deref().unwrap_or(NAMELESS));
            }
        }

        let mut lanes: Vec<Lane> = Vec::new();
        let mut places: HashMap<Key, usize> = HashMap::new();
        let known = self.known(clock);
        for (span, next) in self.spans.iter().zip(self.nexts(clock)) {
            if self.again(span, &known, clock) {
                continue;
            }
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
            let mut bar = match span.what {
                What::Waiting(_) => self.dialog(span, clock),
                _ => bar(span, next, clock),
            };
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

    /// The calls that asked for a permission in the dialog `wait`.
    fn asked<'b>(&'b self, wait: &'b Span) -> impl Iterator<Item = &'b Span> {
        let spans = self.spans.iter().copied();
        spans.filter(|call| call.asked_in(wait))
    }

    /// When the dialog `wait` was answered: once the last of the calls that asked in it ran, if each
    /// said how long it did.
    fn given(&self, wait: &Span, clock: Clock) -> Option<u64> {
        let ran = self.asked(wait).map(Span::ran);
        let ran = ran.collect::<Option<Vec<_>>>()?;
        ran.into_iter().map(|ran| clock.since(ran.ms)).max()
    }

    /// The dialogs known to have been answered, each with whose it is, its start and that moment.
    fn known(&self, clock: Clock) -> Vec<(Option<&str>, u64, u64)> {
        let waits = self.spans.iter();
        let waits = waits.filter(|span| matches!(span.what, What::Waiting(_)));
        let known = waits.filter_map(|wait| {
            let start = clock.since(wait.start.ms);
            Some((wait.who.as_deref(), start, self.given(wait, clock)?))
        });
        known.collect()
    }

    /// Whether `span` is one of the `known` dialogs seen again: Claude Code's late reminder of a
    /// permission opens a second wait when another call's event had closed the first, and no call
    /// asks in that one.
    fn again(&self, span: &Span, known: &[(Option<&str>, u64, u64)], clock: Clock) -> bool {
        let start = clock.since(span.start.ms);
        let within = |&(who, from, given): &(Option<&str>, u64, u64)| {
            who == span.who.as_deref() && from <= start && start <= given
        };
        span.what == What::Waiting(AgentState::WaitingPermission)
            && self.asked(span).next().is_none()
            && known.iter().any(within)
    }

    /// The dialog `span` as a bar.
    fn dialog(&self, span: &Span, clock: Clock) -> Bar {
        let (limit, _) = clock.limit(span);
        let start = clock.since(span.start.ms);
        let bar = |end: Option<u64>, how, unsure| Bar {
            n: span.n,
            start: start.min(limit),
            end: end.map(|end| end.max(start).min(limit)),
            how,
            by: None,
            unsure,
        };
        if let given @ Some(_) = self.given(span, clock) {
            return bar(given, BarState::Ok, false);
        }
        let ran = self.asked(span).filter_map(Span::ran);
        let given = ran.map(|ran| clock.since(ran.ms)).max();
        let unknown = self.asked(span).filter(|call| call.ran().is_none());
        let unknown: Vec<&Span> = unknown.collect();
        let unsure =
            !unknown.is_empty() || span.what == What::Waiting(AgentState::WaitingPermission);
        let Some(End { at, outcome }) = span.end else {
            return bar(None, BarState::Running, unsure);
        };
        // Given at once, the record says.
        let unsure = unsure && at != span.start;
        let closed = given.max(Some(clock.since(at.ms)));
        // Its turn ended with it open.
        if outcome == Outcome::Unfinished {
            return bar(closed, BarState::Interrupted, unsure);
        }
        // Closed by the end of what asked in it, not by something else meanwhile.
        let own = |end: End| end.outcome != Outcome::Unfinished && end.at.sent_ns <= at.sent_ns;
        let by_them = !unknown.is_empty() && unknown.iter().all(|call| call.end.is_some_and(own));
        if !unsure || by_them {
            return bar(closed, BarState::Ok, unsure);
        }
        let ends = unknown
            .iter()
            .map(|call| Some(clock.since(call.end?.at.ms)));
        // Until the last of them is over it may go on.
        let last = |ends: Vec<u64>| ends.into_iter().max().max(closed);
        let ends: Option<Vec<u64>> = ends.collect();
        bar(ends.and_then(last), BarState::Unfinished, false)
    }
}

/// How a subagent whose hooks gave no name is called.
const NAMELESS: &str = "subagent";

/// `span`, no dialog, as a bar; `next`: when the next thing began that shows it was over.
fn bar(span: &Span, next: Option<u64>, clock: Clock) -> Bar {
    let (limit, over) = clock.limit(span);
    let mut start = clock.since(span.start.ms);
    let mut end = span.end.map(|end| clock.since(end.at.ms));
    let mut state = how(span.end);
    if over && end.is_none() {
        (end, state) = (Some(limit), BarState::Unfinished);
    }
    let mut unsure = false;
    if state == BarState::Unfinished {
        // It ran for no longer than since it began, its waits included.
        end = end.min(next.or(end));
    } else if let Some(ran) = span.ran() {
        start = start.max(clock.since(ran.ms));
    } else if span.call().is_some_and(|call| call.permission.is_some()) {
        match end {
            None => (end, state) = (Some(start), BarState::Asking),
            Some(end) => (start, unsure) = (end, true),
        }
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

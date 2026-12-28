//! Agent states from hook events ("Mapeamento de estados" in `docs/hive.md`). Pure logic: the
//! daemon feeds events and the clock in, and sends the resulting `agent_state` messages.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use hive_protocol::{
    AgentEvent, AgentState, Alert, BackgroundAlert, Control, EventKind, ListedAgent, Notification,
    PromptCache, StopReason, Stuck, SubagentState,
};
use serde_json::Value;

use crate::bursts::{Cause, Group};
use crate::reminders::{Mark, Marks, Who};
use crate::rules::{Rule, Seen, Watch};
use crate::running::{Running, effort_after};
use crate::spans::{At, Outcome, Spans};

/// The apps an agent remembers having seen it (29.16): past it, the oldest is forgotten.
pub const SEEN_MOST: usize = 64;

/// The apps of one person an agent remembers having seen it (29.16): past it, that person's
/// oldest is forgotten, so one teammate cycling app ids never pushes out the others' marks.
pub const SEEN_PER_PERSON: usize = 8;

/// The person of an app's key (`login\napp`).
fn person_of(key: &str) -> &str {
    key.split('\n').next().unwrap_or_default()
}

/// Subagents kept per agent; later ones are ignored, so a message always fits in a frame.
const MAX_SUBAGENTS: usize = 32;

/// Longest subagent id or type kept (real ones are short); longer ones are ignored.
const MAX_ID: usize = 256;

/// Longest worktree path or subagent cwd used to link a subagent to its own worktree.
const MAX_PATH: usize = 4096;

/// Background launches remembered per subagent; the oldest is forgotten first.
const MAX_LAUNCHED: usize = 32;

/// What a dialog asks (36.10).
#[derive(Debug)]
struct Asked {
    /// The state it is of: the question goes when the one that asks leaves it.
    state: AgentState,
    text: String,
    /// Wall clock (ms since the epoch) when it opened.
    since_ms: u64,
}

/// The agent's turn failed.
#[derive(Debug)]
struct Stopped {
    /// Why, when that stops others too (36.11).
    reason: Option<StopReason>,
    /// The group it is in for each person it alerted, connected or not. A group is over once no
    /// agent holds it, so nothing else may keep one.
    groups: HashMap<Who, Arc<Group>>,
    /// The groups it was in when its terminal was closed (36.20), which it holds no more: it is
    /// in them again after an Undo, those not over meanwhile.
    aside: Option<HashMap<Who, Weak<Group>>>,
}

/// A detected agent: its terminal and the state of it and its live subagents.
#[derive(Debug)]
pub struct Agent {
    /// Terminal channel (`HIVE_TERMINAL_ID`) the agent runs in.
    pub channel: u32,
    /// The project of its worktree, as its `AgentDetected` said.
    pub project: Option<String>,
    /// The worktree the agent itself was placed in (#19). Subagents are linked to other
    /// worktrees only when it is known.
    pub worktree: Option<String>,
    /// The folder the agent runs in, from its `SessionStart`: where to resume it.
    pub cwd: Option<String>,
    /// The session's name from its log (the user's, else Claude's), once known.
    pub title: Option<String>,
    /// Its transcript, from its `SessionStart`'s `transcript_path` (unchecked: it is checked
    /// to lie in Claude's projects folder when read). Its subagents' lie beside it.
    pub transcript: Option<std::path::PathBuf>,
    /// Its tokens, read from `transcript` by the daemon.
    pub usage: crate::transcript::Usage,
    /// Its prompt cache as its statusline last said (36.17), bounded by the daemon.
    pub cache: Option<PromptCache>,
    /// Its terminal's Claude config folder (see `Terminal::claude_dir`).
    pub claude_dir: Option<String>,
    state: AgentState,
    /// In start order, except that a teammate going idle moves to the end.
    subagents: Vec<SubagentState>,
    /// Live subagents known to be agent team teammates, from their `TeammateIdle`: they stay
    /// listed at the end of a turn (their `SubagentStop` makes them idle) until they end.
    teammates: HashSet<String>,
    /// The last cwd placed per live subagent, so `place` runs once per cwd.
    placed: HashMap<String, String>,
    /// Background task ids each live subagent launched (Bash `run_in_background`, `Monitor`,
    /// a background `Agent`), from its `PostToolUse` `tool_response`.
    launched: HashMap<String, Vec<String>>,
    /// Subagents that ended their turn (`SubagentStop`) while one of their launches still
    /// runs: kept listed, working, until woken or until none of those runs any more.
    waiting: HashSet<String>,
    /// Last hook event for the agent or a subagent; silence is counted from here at the latest.
    last_event: Instant,
    /// The latest `sent_ns` applied to the agent itself (key `None`) and to each live subagent:
    /// an older event arrived late and does not change that one's state or activity.
    stamps: HashMap<Option<String>, u64>,
    /// Whether its terminal is the one in view in the focused app window (the app's `view`);
    /// the daemon keeps it current (`watch`).
    pub watched: bool,
    /// The apps whose focused window has its terminal in view (29.16), each by its key (its
    /// person and app launch, so the same app reconnecting is the same): `watched` is whether
    /// any has. The daemon keeps it current ([`Agent::viewed_by`]).
    pub watchers: HashSet<String>,
    /// It waited for you while watched (15.6), was interrupted, or its turn ended with
    /// subagents still at work (13.3): not pending until its state changes.
    seen: bool,
    /// Seen for every session (29.16): interrupted, or waiting for you with a subagent still in
    /// its turn (13.3); until its state changes.
    seen_by_all: bool,
    /// The apps that saw it waiting for you in their own view (15.6, 29.16), by key, oldest
    /// first, at most [`SEEN_MOST`], until its state changes.
    seen_by: Vec<String>,
    /// What each person asked of it (36.9): kept pending, or reminded of later.
    marks: Marks,
    /// Its turn ended with subagents still at work, so the "finished" alert was held back: the
    /// next `Stop` with none at work gives it, even with nothing shown changing in between.
    held: bool,
    /// A `Stop` of the agent itself was just applied.
    turn_ended: bool,
    /// It waits for you because the user interrupted it, until its state changes.
    interrupted: bool,
    /// What the agent itself is doing, from its last tool call; cleared when its turn ends.
    activity: Option<String>,
    /// What the dialog of the agent itself (key `None`) and of each subagent on one asks
    /// (36.10): forgotten when that one leaves its state.
    asks: HashMap<Option<String>, Asked>,
    /// Its turn failed (36.11, 36.13), until it works, asks for something or ends one: Claude
    /// Code's idle notice makes a failed agent wait for you, still stopped.
    stopped: Option<Stopped>,
    /// Its state and activity when a compaction began (`PreCompact`), back at `PostCompact`.
    compacting: Option<(AgentState, Option<String>)>,
    /// Wall clock (ms since the epoch) when the displayed state began.
    since_ms: u64,
    /// Its and its subagents' background commands (28.8).
    background: crate::background::Commands,
    /// What it and its subagents did, and when (37.6).
    spans: Spans,
    /// How long one command may run before it looks stuck (the `agents.long_command_mins`
    /// setting), as [`Agent::look_stuck`] was last told.
    long_command: Duration,
    /// Those that look stuck: the agent itself (key `None`), its subagents.
    stuck: HashMap<Option<String>, Stuck>,
    /// What it did that the user's own alert rules look back at (37.9).
    rules: Watch,
    /// A moment and its wall clock time: wall times are counted from here with the monotonic
    /// clock, so the caller's clocks are the only ones used. Set again by [`Agent::clock`].
    origin: (Instant, u64),
}

impl Agent {
    /// An agent that just sent `SessionStart`, `now` being `wall_ms` on the wall clock (ms
    /// since the epoch).
    pub fn new(channel: u32, now: Instant, wall_ms: u64) -> Self {
        Self {
            channel,
            project: None,
            worktree: None,
            cwd: None,
            title: None,
            transcript: None,
            usage: Default::default(),
            cache: None,
            claude_dir: None,
            state: AgentState::Idle,
            subagents: Vec::new(),
            teammates: HashSet::new(),
            placed: HashMap::new(),
            launched: HashMap::new(),
            waiting: HashSet::new(),
            last_event: now,
            stamps: HashMap::new(),
            watched: false,
            watchers: HashSet::new(),
            seen: false,
            seen_by_all: false,
            seen_by: Vec::new(),
            marks: Marks::new(),
            held: false,
            turn_ended: false,
            interrupted: false,
            activity: None,
            asks: HashMap::new(),
            stopped: None,
            compacting: None,
            since_ms: wall_ms,
            background: Default::default(),
            spans: Spans::default(),
            long_command: Duration::MAX,
            stuck: HashMap::new(),
            rules: Watch::default(),
            origin: (now, wall_ms),
        }
    }

    /// Its terminal came into view in the focused window of the sessions `watchers`, or left
    /// the others' (the apps' `view`). Waiting for you in view is seen (15.6), by each of them
    /// (29.16): not pending until its state changes; a dialog or an error stays pending.
    /// Returns the new message when it changed, or when a session saw it now.
    pub fn watch(&mut self, id: &str, watchers: HashSet<String>) -> Option<Control> {
        let before = (self.message(id), self.seen_by.clone());
        let waits = self.displayed() == AgentState::WaitingYou;
        for key in watchers.iter().filter(|_| waits) {
            self.remember(key);
        }
        self.viewed_by(watchers);
        self.seen |= self.watched && waits;
        let after = self.message(id);
        (after != before.0 || self.seen_by != before.1).then_some(after)
    }

    /// The app `key` saw it: remembered, within [`SEEN_PER_PERSON`] and [`SEEN_MOST`].
    fn remember(&mut self, key: &str) {
        if self.seen_by.iter().any(|k| k == key) {
            return;
        }
        let person = person_of(key);
        let theirs: Vec<usize> = (self.seen_by.iter().enumerate())
            .filter(|(_, k)| person_of(k) == person)
            .map(|(i, _)| i)
            .collect();
        if theirs.len() >= SEEN_PER_PERSON {
            self.seen_by.remove(theirs[0]);
        }
        self.seen_by.push(key.to_owned());
        let over = self.seen_by.len().saturating_sub(SEEN_MOST);
        self.seen_by.drain(..over);
    }

    /// The sessions with its terminal in view now (29.16): nothing is sent, its next message
    /// says what changed.
    pub fn viewed_by(&mut self, watchers: HashSet<String>) {
        self.watched = !watchers.is_empty();
        self.watchers = watchers;
    }

    /// Whether the app `key` saw it waiting for you (15.6, in its own view), or it is seen for
    /// everyone: not pending for that app (29.16).
    pub fn seen_by(&self, key: &str) -> bool {
        self.seen_where(&|k| k == key)
    }

    /// Whether it is seen for everyone, or an app whose key `by` takes saw it.
    pub fn seen_where(&self, by: &dyn Fn(&str) -> bool) -> bool {
        self.seen_by_all || self.seen_by.iter().any(|k| by(k))
    }

    /// Forgets that the apps whose key `keep` refuses saw it (their person left the Sharing
    /// list).
    pub fn forget_seen(&mut self, keep: &dyn Fn(&str) -> bool) {
        self.seen_by.retain(|k| keep(k));
    }

    /// Forgets what the teammates `listed` refuses asked of it (36.9), and their groups (36.11).
    pub fn forget_people(&mut self, listed: &dyn Fn(&str) -> bool) {
        (self.marks).retain(|who, _| who.as_deref().is_none_or(listed));
        if let Some(stop) = &mut self.stopped {
            (stop.groups).retain(|who, _| who.as_deref().is_none_or(listed));
            if let Some(aside) = &mut stop.aside {
                aside.retain(|who, _| who.as_deref().is_none_or(listed));
            }
        }
    }

    /// What each person asked of it (36.9).
    pub fn marks(&self) -> &Marks {
        &self.marks
    }

    /// The marks its session had before the service or the session started again (36.9).
    pub fn restore(&mut self, marks: Marks) {
        self.marks = marks;
    }

    /// Whether it waits for someone, or is idle (a resumed session): it may be kept pending or
    /// reminded of (36.9), and an agent at work may not.
    pub fn rests(&self) -> bool {
        !matches!(
            self.displayed(),
            AgentState::Working | AgentState::WithSubagents | AgentState::Ended
        )
    }

    /// `who` asked for `mark`, or for none.
    pub fn mark(&mut self, who: Who, mark: Option<Mark>) {
        match mark {
            Some(mark) => self.marks.insert(who, mark),
            None => self.marks.remove(&who),
        };
    }

    /// `people` have its terminal in view: one whose reminder came has seen it, as a new waiting
    /// for you is (15.6). A dialog or an error stays pending, and so does a kept one. Whether
    /// that changed something.
    pub fn looked_at(&mut self, people: &HashSet<Who>) -> bool {
        let before = self.marks.len();
        if self.quiet() {
            (self.marks).retain(|who, mark| *mark != Mark::Due || !people.contains(who));
        }
        self.marks.len() != before
    }

    /// The people whose reminder's time came by `now_ms`, each with that time.
    pub fn due(&self, now_ms: u64) -> impl Iterator<Item = (&Who, u64)> {
        self.marks.iter().filter_map(move |(who, mark)| match mark {
            Mark::Remind { at_ms } if *at_ms <= now_ms => Some((who, *at_ms)),
            _ => None,
        })
    }

    /// `who`'s reminder came: it is pending for them again, unless they have it in view
    /// (`viewing`).
    pub fn remind(&mut self, who: &Who, viewing: &HashSet<Who>) {
        self.mark(who.clone(), Some(Mark::Due));
        self.looked_at(viewing);
    }

    /// The `agent_state` of a reminder that came: it alerts as a new pending agent.
    pub fn reminder(&self, id: &str) -> Control {
        let alert = Alert::entering(self.displayed()).unwrap_or(Alert::Waiting);
        self.status(id, Some(alert))
    }

    /// Waiting for you or idle: nothing on screen asks for an answer.
    fn quiet(&self) -> bool {
        matches!(self.displayed(), AgentState::Idle | AgentState::WaitingYou)
    }

    /// The clocks agree again: `now` is `wall_ms` on the wall clock. The monotonic clock stops
    /// while the Mac sleeps and the wall clock does not, so the caller sets both before each
    /// change, or a state would begin as long before as the Mac slept since the agent began.
    pub fn clock(&mut self, now: Instant, wall_ms: u64) {
        self.origin = (now, wall_ms);
    }

    /// `now` on the wall clock.
    fn wall(&self, now: Instant) -> u64 {
        let (at, ms) = self.origin;
        ms + now.saturating_duration_since(at).as_millis() as u64
    }

    /// Applies one hook event of this agent (or of one of its subagents), stamped `sent_ns`
    /// by `hive hook` (`Control::Hook`). `place` answers the worktree containing a cwd; it is
    /// slow, so it is asked once per new subagent cwd. Returns the new message when it changed.
    ///
    /// Hook calls reach the service in any order (each on its own connection), so an event
    /// older than the last one applied to the same agent or subagent keeps only what does not
    /// depend on order (worktrees, background launches, a subagent leaving): its state and
    /// activity are not applied.
    ///
    /// A subagent owns a worktree (#22) when a `WorktreeCreate` carries its `agent_id`, or
    /// else when its own events come from a worktree other than its agent's (the `cwd`
    /// follows Claude into the worktree). It loses it on that worktree's `WorktreeRemove`, or
    /// by leaving. To confirm by spike 1.12: whether `WorktreeCreate` carries `agent_id`, and
    /// that a subagent's events carry its own `cwd`.
    ///
    /// A subagent leaves on its `SubagentStop`, unless a background task it launched is still
    /// in that payload's `background_tasks` (Claude Code lists the session's running ones on
    /// every `Stop`/`SubagentStop`): it waits to be woken by it. A waiting subagent leaves
    /// when a later `background_tasks` no longer has any of its launches, or when its own
    /// worktree is removed. A subagent whose run fails (its `StopFailure`) gets no
    /// `SubagentStop` (27.7): it leaves on its failure, or waits the same way.
    ///
    /// An agent team teammate does not leave when its turn ends: it stays listed, idle, until
    /// its own `SessionEnd` or its agent's, and its next `SubagentStart` makes it work again.
    /// Whether it sends `SubagentStop`, `TeammateIdle` or both, and in which order, is not
    /// documented (26.10), so each order ends the same: `TeammateIdle` alone makes it idle at
    /// the end of the list, after a `SubagentStop` that made it leave it joins again there, and
    /// a `SubagentStop` once it is known as a teammate only makes it idle.
    pub fn apply(
        &mut self,
        id: &str,
        event: &AgentEvent,
        sent_ns: u64,
        now: Instant,
        place: &dyn Fn(&str) -> Option<String>,
    ) -> Option<Control> {
        let stream = event.subagent.as_ref().map(|s| s.id.clone());
        let stale = self.stamps.get(&stream).is_some_and(|&last| sent_ns < last);
        let message = self.changed(id, now, false, |agent| {
            agent.last_event = now;
            agent.follow_background(event, sent_ns, now);
            let ms = agent.wall(now);
            agent.spans.follow(event, At { sent_ns, ms, now });
            if let EventKind::WorktreeRemoved { path: Some(path) } = &event.kind {
                let gone = agent
                    .subagents
                    .iter()
                    .filter(|s| agent.waiting.contains(&s.id) && s.worktree.as_ref() == Some(path));
                for id in gone.map(|s| s.id.clone()).collect::<Vec<_>>() {
                    agent.leave(&id);
                }
                for sub in &mut agent.subagents {
                    if sub.worktree.as_ref() == Some(path) {
                        sub.worktree = None;
                    }
                }
            }
            let live = event.raw.get("background_tasks").and_then(Value::as_array);
            let stopped = match (&event.subagent, &event.kind) {
                (Some(sub), EventKind::SubagentStopped) => Some(&sub.id),
                _ => None,
            };
            if let Some(id) = stopped.filter(|id| !agent.teammates.contains(*id)) {
                agent.waiting.insert(id.clone());
            }
            if stopped.is_some() || live.is_some() {
                agent.prune(live.map_or(&[], Vec::as_slice));
            }
            if let (Some(sub), EventKind::TurnFailed { .. }) = (&event.subagent, &event.kind)
                && !agent.teammates.contains(&sub.id)
            {
                return agent.fail(&sub.id);
            }
            let Some(sub) = &event.subagent else {
                // A teammate's `TeammateIdle` without its `agent_id` names no line to change,
                // and it is not the agent's own: its state and compaction go on.
                if stale || event.kind == EventKind::TeammateIdled {
                    return;
                }
                agent.usage.follow(event);
                agent.turn_ended = event.kind == EventKind::TurnFinished;
                // A compaction shows as working, then gives back what it interrupted.
                let saved = agent.compacting.take();
                match event.kind {
                    EventKind::CompactStarted => {
                        agent.compacting =
                            saved.or_else(|| Some((agent.state, agent.activity.clone())));
                    }
                    EventKind::CompactFinished => {
                        if let Some((state, activity)) = saved {
                            (agent.state, agent.activity) = (state, activity);
                        }
                        return;
                    }
                    _ => {}
                }
                if let Some(state) = state_of(&event.kind, agent.state) {
                    // A failure of one that failed already alerts nobody, and changes no group.
                    if let (EventKind::TurnFailed { error }, true) =
                        (&event.kind, agent.state != AgentState::Error)
                    {
                        agent.stopped = Some(Stopped {
                            reason: stop_reason(error.as_deref()),
                            groups: HashMap::new(),
                            aside: None,
                        });
                    }
                    agent.state = state;
                    agent.asking(None, state, event, now);
                }
                return follow(&mut agent.activity, event);
            };
            // `SubagentStop` has no state: a kept subagent is left as `prune` set it below.
            if let EventKind::SessionEnded { .. } = event.kind {
                return agent.leave(&sub.id);
            }
            let known = agent.subagents.iter().position(|s| s.id == sub.id);
            let current = known.map_or(AgentState::Idle, |i| agent.subagents[i].state);
            let state =
                if event.kind == EventKind::SubagentStopped && agent.teammates.contains(&sub.id) {
                    Some(AgentState::Idle)
                } else {
                    state_of(&event.kind, current)
                };
            if let Some(i) = known
                && !stale
            {
                follow(&mut agent.subagents[i].activity, event);
                runs(&mut agent.subagents[i], event);
            }
            if let EventKind::WorktreeCreated {
                path: Some(path), ..
            } = &event.kind
            {
                if let Some(i) = known
                    && path.len() <= MAX_PATH
                {
                    agent.subagents[i].worktree = Some(path.clone());
                }
                return;
            }
            let Some(state) = state else { return };
            if !stale {
                agent.waiting.remove(&sub.id);
            }
            let mut i = match known {
                Some(i) => i,
                None if agent.subagents.len() < MAX_SUBAGENTS
                    && sub.id.len() <= MAX_ID
                    && sub.agent_type.as_ref().is_none_or(|t| t.len() <= MAX_ID) =>
                {
                    let mut new = SubagentState {
                        id: sub.id.clone(),
                        agent_type: sub.agent_type.clone(),
                        teammate_name: None,
                        state,
                        worktree: None,
                        activity: event.activity.clone(),
                        since_ms: 0,
                        model: None,
                        effort: None,
                        // Said by `status`.
                        stuck: None,
                    };
                    runs(&mut new, event);
                    agent.subagents.push(new);
                    agent.subagents.len() - 1
                }
                None => return,
            };
            if event.kind == EventKind::TeammateIdled {
                agent.teammates.insert(sub.id.clone());
                if !stale {
                    agent.subagents[i..].rotate_left(1);
                    i = agent.subagents.len() - 1;
                }
            }
            if !stale {
                agent.asking(Some(&sub.id), state, event, now);
            }
            let known = &mut agent.subagents[i];
            if !stale {
                known.state = state;
            }
            if sub.teammate_name.is_some() {
                known.teammate_name = sub.teammate_name.clone();
            }
            if let Some(task) = launch(&event.raw) {
                let ids = agent.launched.entry(sub.id.clone()).or_default();
                if ids.len() == MAX_LAUNCHED {
                    ids.remove(0);
                }
                ids.push(task);
            }
            // Without a hook naming it, a subagent's worktree is where its events come from.
            let (Some(cwd), Some(own), None) = (&event.cwd, &agent.worktree, &known.worktree)
            else {
                return;
            };
            if cwd.len() > MAX_PATH || agent.placed.get(&sub.id) == Some(cwd) {
                return;
            }
            agent.placed.insert(sub.id.clone(), cwd.clone());
            known.worktree = place(cwd).filter(|w| w != own);
        });
        // Only live subagents keep a stamp, so there are at most `MAX_SUBAGENTS` of them.
        let live = stream
            .as_ref()
            .is_none_or(|sub| self.subagents.iter().any(|s| &s.id == sub));
        if live {
            let last = self.stamps.entry(stream).or_default();
            *last = sent_ns.max(*last);
        }
        message
    }

    /// The agent itself (`who` none) or a subagent goes to `state` with `event`: what it asks now
    /// (36.10), if anything. A `Notification` only reminds of a dialog already open; what one that
    /// left its dialog asked goes with [`Agent::forget_answered`]. The same text again is the
    /// same dialog (its `PermissionRequest` after its `PreToolUse`), open since it first came.
    fn asking(
        &mut self,
        who: Option<&String>,
        state: AgentState,
        event: &AgentEvent,
        now: Instant,
    ) {
        if !dialog(state) || matches!(event.kind, EventKind::Notification { .. }) {
            return;
        }
        let last = self.asks.remove(&who.cloned());
        if let Some(text) = event.asks.clone() {
            let same = last.filter(|last| last.text == text);
            let since_ms = same.map_or_else(|| self.wall(now), |last| last.since_ms);
            let asked = Asked {
                state,
                text,
                since_ms,
            };
            self.asks.insert(who.cloned(), asked);
        }
    }

    /// Forgets what each one that left its dialog asked (36.10); a compaction gives the agent its
    /// dialog back.
    fn forget_answered(&mut self) {
        let saved = self.compacting.as_ref().map(|(state, _)| *state);
        self.asks.retain(|who, asked| match who {
            None => self.state == asked.state || saved == Some(asked.state),
            Some(id) => (self.subagents.iter()).any(|s| s.id == *id && s.state == asked.state),
        });
    }

    /// The failure it stopped on, while that is what it shows.
    fn stop(&self) -> Option<&Stopped> {
        let shown = self.state == self.displayed();
        self.stopped.as_ref().filter(|_| shown)
    }

    /// What stopped it, and others with it (36.11), while that is what it shows.
    pub fn cause(&self) -> Option<Cause> {
        let reason = self.stop()?.reason?;
        let account = self.claude_dir.clone();
        Some(Cause { account, reason })
    }

    /// It is in these groups, one for each person its stop alerts.
    pub fn grouped(&mut self, groups: HashMap<Who, Arc<Group>>) {
        self.stopped = self.stopped.take().map(|stop| Stopped { groups, ..stop });
    }

    /// Its closed terminal is held for its Undo (36.20): it is in no group.
    pub fn leave_groups(&mut self) {
        if let Some(stop) = &mut self.stopped {
            let weak = |(who, group): (Who, Arc<Group>)| (who, Arc::downgrade(&group));
            stop.aside = Some(stop.groups.drain().map(weak).collect());
        }
    }

    /// Its terminal is taken back: it is in its groups again, but those over meanwhile. True when
    /// it stopped since that terminal was closed, so that it is in none yet.
    pub fn back_in_groups(&mut self) -> bool {
        let Some(stop) = &mut self.stopped else {
            return false;
        };
        let Some(aside) = stop.aside.take() else {
            return true;
        };
        let live = |(who, group): (Who, Weak<Group>)| Some((who, group.upgrade()?));
        stop.groups = aside.into_iter().filter_map(live).collect();
        false
    }

    /// `who`'s group it stopped in, while that is what it shows.
    pub fn group(&self, who: &Who) -> Option<&Group> {
        self.stop()?.groups.get(who).map(Arc::as_ref)
    }

    /// What the dialog `shown` asks (36.10): the agent's own first, then its subagents' in order.
    fn asked(&self, shown: AgentState) -> Option<&Asked> {
        let own = (self.state == shown).then_some(None);
        let subagents = self.subagents.iter().filter(|s| s.state == shown);
        (own.into_iter())
            .chain(subagents.map(|s| Some(s.id.clone())))
            .filter_map(|who| self.asks.get(&who))
            // Not the one a compaction set aside.
            .find(|asked| asked.state == shown)
    }

    /// The background commands an event tells of (28.8), whatever its order: a launch, a
    /// `background_tasks` list (its own order check is by `sent_ns`), or the agent's own
    /// `SessionEnd`, which forgets them all with no message.
    fn follow_background(&mut self, event: &AgentEvent, sent_ns: u64, now: Instant) {
        let wall = self.wall(now);
        let by = event.subagent.as_ref().map(|s| s.id.as_str());
        match (&event.kind, by) {
            (EventKind::ToolFinished { .. }, _) => {
                self.background.launch(&event.raw, by, sent_ns, wall, now);
            }
            (EventKind::SessionEnded { .. }, None) => self.background.clear(),
            _ => {}
        }
        if let Some(live) = event.raw.get("background_tasks").and_then(Value::as_array) {
            self.background.reconcile(live, sent_ns, wall, now);
        }
    }

    /// The `background_finished` messages of the commands that ended since the last call,
    /// in the order they ended: a failure notifies when the agent is out of view.
    pub fn finished(&mut self, id: &str) -> Vec<Control> {
        let watched = self.watched;
        let ended = self.background.take_ended().into_iter();
        ended
            .map(|ended| Control::BackgroundFinished {
                agent: id.to_owned(),
                id: ended.command.id,
                kind: ended.command.kind,
                command: ended.command.command,
                description: ended.command.description,
                by: ended.command.by,
                status: ended.status,
                exit: ended.exit,
                secs: ended.secs,
                alert: ended.alert,
                notify: ended.alert == BackgroundAlert::Failed && !watched,
                // Each session's own (`daemon::alerting`).
                quiet: false,
            })
            .collect()
    }

    /// Drops the background commands that ended 10 s or more before `now`; the new message
    /// when any went.
    pub fn expire(&mut self, id: &str, now: Instant) -> Option<Control> {
        self.background.expire(now).then(|| self.message(id))
    }

    /// What the agent and its subagents did, and when (37.6).
    pub fn spans(&self) -> &Spans {
        &self.spans
    }

    pub fn spans_mut(&mut self) -> &mut Spans {
        &mut self.spans
    }

    /// Those that look stuck, as the last message says (37.6): the agent itself (key `None`), its
    /// subagents by id.
    pub fn stuck(&self) -> &HashMap<Option<String>, Stuck> {
        &self.stuck
    }

    /// Looks again at which of them look stuck, one command being long after `long`; the new
    /// message when that changed.
    pub fn look_stuck(&mut self, id: &str, long: Duration, now: Instant) -> Option<Control> {
        self.long_command = long;
        if self.stuck_now(now) == self.stuck {
            return None;
        }
        self.changed(id, now, false, |_| {})
    }

    /// Its session began before Hive saw it (37.9): the context it has is no news.
    pub fn resumed(&mut self) {
        self.rules.resumed = true;
    }

    /// It takes the place of `known`, the same session's (37.9): a start said again is not a way
    /// round the time between a rule's alerts.
    pub fn again(&mut self, known: &mut Self) {
        self.rules = std::mem::take(&mut known.rules).again();
    }

    /// The user's own alert `rules` (37.9) that alert for `event`, applied already.
    pub fn rules_met(&mut self, rules: &[Rule], event: &AgentEvent, now: Instant) -> Vec<Rule> {
        let who = event.subagent.as_ref().map(|sub| sub.id.as_str());
        let subagent = self.subagents.iter().find(|s| Some(s.id.as_str()) == who);
        let theirs = subagent.and_then(|sub| sub.worktree.clone());
        let own = self.worktree.as_ref().or(self.cwd.as_ref()).cloned();
        let folders: Vec<String> = theirs.into_iter().chain(own).collect();
        let seen = Seen {
            event,
            folders: &folders,
            began: self.spans.began(who, &event.raw),
        };
        let met = self.rules.event(rules, seen, now);
        let subagents = &self.subagents;
        self.rules
            .keep(&|id| subagents.iter().any(|sub| sub.id == id));
        met
    }

    /// The `rules` that alert for its context, for what looks stuck, or for what came too soon
    /// after their last alert: looked at every tick (37.9).
    pub fn rules_look(&mut self, rules: &[Rule], now: Instant) -> Vec<Rule> {
        let used = self.usage.listed();
        let context = used.map(|used| (used.context_tokens, used.context_limit));
        let subagents = self.subagents.iter().map(|s| (Some(&s.id), s.state));
        let all = std::iter::once((None, self.state)).chain(subagents);
        let dialogs = all.filter(|(_, state)| dialog(*state));
        let dialogs = dialogs.map(|(who, _)| who.cloned()).collect();
        self.rules.look(rules, context, &self.stuck, &dialogs, now)
    }

    /// The agent and its subagents that look stuck, among those shown working: one on a dialog,
    /// or waiting for you, says so instead.
    fn stuck_now(&self, now: Instant) -> HashMap<Option<String>, Stuck> {
        let subagents = self.subagents.iter().map(|s| (Some(&s.id), s.state));
        let all = std::iter::once((None, self.state)).chain(subagents);
        all.filter(|(_, state)| *state == AgentState::Working)
            .filter_map(|(who, _)| {
                let who = who.cloned();
                let stuck = self.spans.stuck(who.as_deref(), self.long_command, now)?;
                Some((who, stuck))
            })
            .collect()
    }

    /// The dialogs open now, for the record of what the agent did.
    fn follow_dialogs(&mut self, now: Instant) {
        let ms = self.wall(now);
        let subagents = self.subagents.iter();
        let subagents = subagents.map(|s| (Some(s.id.as_str()), s.state));
        let dialogs: Vec<_> = std::iter::once((None, self.state))
            .chain(subagents)
            .filter(|(_, state)| dialog(*state))
            .collect();
        self.spans.waits(&dialogs, ms, now);
    }

    /// Keeps each waiting subagent's launches that are still in `live` (`background_tasks`),
    /// working; one with none left leaves.
    fn prune(&mut self, live: &[Value]) {
        let live: HashSet<&str> = live
            .iter()
            .filter_map(|t| t.get("id").and_then(Value::as_str))
            .collect();
        let mut gone = Vec::new();
        for id in &self.waiting {
            let ids = self.launched.entry(id.clone()).or_default();
            ids.retain(|t| live.contains(t.as_str()));
            if ids.is_empty() {
                gone.push(id.clone());
            }
        }
        for id in &gone {
            self.leave(id);
        }
        // A waiting subagent is listed: its launches were recorded on its line.
        let waiting = &self.waiting;
        for sub in self
            .subagents
            .iter_mut()
            .filter(|s| waiting.contains(&s.id))
        {
            sub.state = AgentState::Working;
        }
    }

    /// A subagent's run ended on an API error (its `StopFailure`): Claude Code gives the
    /// failure to the agent and sends no `SubagentStop`, so it leaves now, unless one of its
    /// launches may still wake it: then it waits (5.10) until a `background_tasks` without
    /// them. Its `StopFailure` lists none, so the other waiting subagents are left as they are.
    fn fail(&mut self, id: &str) {
        if self.launched.get(id).is_none_or(Vec::is_empty) {
            return self.leave(id);
        }
        self.waiting.insert(id.to_owned());
        for sub in self.subagents.iter_mut().filter(|s| s.id == id) {
            sub.state = AgentState::Working;
            sub.activity = None;
        }
    }

    /// Forgets a subagent.
    fn leave(&mut self, id: &str) {
        self.subagents.retain(|s| s.id != id);
        self.teammates.remove(id);
        self.placed.remove(id);
        self.stamps.remove(&Some(id.to_owned()));
        self.launched.remove(id);
        self.waiting.remove(id);
    }

    /// Rule 2, checked periodically: after `silence` (the `agents.silence_secs` setting)
    /// without terminal output (nor hook events), working becomes waiting for you: the agent
    /// was likely interrupted (Esc/Ctrl+C fire no `Stop`) and the transcript did not say so.
    /// A dialog (permission, question, plan) is static, so it never decays. Output alone
    /// never moves a state back; only hook events do. A subagent waiting on a background task
    /// is silent by design and keeps working.
    pub fn reconcile(
        &mut self,
        id: &str,
        silence: Duration,
        last_output: Instant,
        now: Instant,
    ) -> Option<Control> {
        if now.saturating_duration_since(last_output.max(self.last_event)) < silence {
            return None;
        }
        self.changed(id, now, false, |agent| {
            let silent = Outcome::Unfinished;
            agent.settle(silent, now, |state| state == AgentState::Working)
        })
    }

    /// The transcript says the user interrupted the agent (Esc/Ctrl+C, or declined a dialog):
    /// it and its subagents working or on a dialog wait for you, already seen (the user
    /// caused it, so nothing alerts).
    pub fn interrupt(&mut self, id: &str, now: Instant) -> Option<Control> {
        self.changed(id, now, true, |agent| {
            let hit = |state| state == AgentState::Working || dialog(state);
            agent.settle(Outcome::Interrupted, now, hit)
        })
    }

    /// Whether it may be interrupted: working or on a dialog, itself or through a subagent.
    /// The daemon then reads its transcript every tick.
    pub fn busy(&self) -> bool {
        let shown = self.displayed();
        matches!(shown, AgentState::Working | AgentState::WithSubagents) || dialog(shown)
    }

    /// Working or with subagents at work (🔵, 🟣), as shown: the computer is kept awake
    /// meanwhile (17.17).
    pub fn works(&self) -> bool {
        matches!(
            self.displayed(),
            AgentState::Working | AgentState::WithSubagents
        )
    }

    /// The agent and its subagents (not those waiting on a background task) in a state `hit`
    /// accepts wait for you; the turn and the tool call they were on are over, with `outcome`.
    fn settle(&mut self, outcome: Outcome, now: Instant, hit: impl Fn(AgentState) -> bool) {
        let ms = self.wall(now);
        let waiting = &self.waiting;
        let subagents = self.subagents.iter_mut();
        let subagents = subagents
            .filter(|s| !waiting.contains(&s.id))
            .map(|s| (Some(s.id.as_str()), &mut s.state, &mut s.activity));
        let own = (None, &mut self.state, &mut self.activity);
        for (who, state, activity) in std::iter::once(own).chain(subagents) {
            if hit(*state) {
                self.spans.cut(who, outcome, ms, now);
                *state = AgentState::WaitingYou;
                *activity = None;
            }
        }
    }

    /// The `agent_state` message, without an alert (the first one, the snapshot after
    /// `Welcome`). Rule 1: the most urgent of the agent, its subagents and "with subagents"
    /// (when any is live) is shown. A seen agent is not pending.
    pub fn message(&self, id: &str) -> Control {
        self.status(id, None)
    }

    /// The `agent_detected` message: where the agent runs.
    pub fn detected(&self, id: &str) -> Control {
        Control::AgentDetected {
            id: id.to_owned(),
            project: self.project.clone(),
            worktree: self.worktree.clone(),
            cwd: self.cwd.clone(),
        }
    }

    /// The `agent_cache` of its prompt cache, when it has one (36.17).
    pub fn cache_message(&self, id: &str) -> Option<Control> {
        self.cache.map(|cache| Control::AgentCache {
            id: id.to_owned(),
            cache: Some(cache),
        })
    }

    /// The agent for `hive agents` (28.10): what [`Self::detected`], [`Self::message`], its
    /// title and its usage tell the app.
    pub fn listed(&self, id: &str) -> ListedAgent {
        let state = self.displayed();
        ListedAgent {
            id: id.to_owned(),
            terminal: self.channel,
            project: self.project.clone(),
            worktree: self.worktree.clone(),
            cwd: self.cwd.clone(),
            title: self.title.clone(),
            state,
            pending: state.pending() && !self.seen,
            since_ms: self.since_ms,
            activity: self.activity.clone(),
            subagents: self.subagents.clone(),
            usage: self.usage.listed(),
        }
    }

    fn status(&self, id: &str, alert: Option<Alert>) -> Control {
        let state = self.displayed();
        let stuck = |who: Option<String>| self.stuck.get(&who).cloned();
        let subagents = self.subagents.iter().map(|sub| SubagentState {
            stuck: stuck(Some(sub.id.clone())),
            ..sub.clone()
        });
        let asked = self.asked(state);
        Control::AgentState {
            id: id.to_owned(),
            state,
            urgency: state.urgency(),
            pending: state.pending() && !self.seen,
            interrupted: self.interrupted,
            alert,
            // Out of view only: an agent in the focused window's view is seen as it changes.
            notify: alert.is_some() && !self.watched,
            subagents: subagents.collect(),
            activity: self.activity.clone(),
            asks: asked.map(|asked| asked.text.clone()),
            asks_since_ms: asked.map(|asked| asked.since_ms),
            since_ms: self.since_ms,
            background: self.background.listed(),
            // Each session's own (`daemon::alerting`).
            kept: false,
            remind_at: None,
            quiet: false,
            stop: None,
            failed: self.stop().is_some(),
            stuck: stuck(None),
        }
    }

    /// The worktrees its live subagents work in as their own.
    fn own_worktrees(&self) -> impl Iterator<Item = &String> {
        self.subagents.iter().filter_map(|s| s.worktree.as_ref())
    }

    /// It, or one of its subagents, may be writing files in the worktree `worktree` (37.13): it
    /// is in a turn, and one of them works there.
    pub(crate) fn works_in(&self, worktree: &str) -> bool {
        let mut own = self.own_worktrees().chain(&self.worktree);
        self.displayed().writes() && own.any(|w| w == worktree)
    }

    /// A subagent is still in its turn (13.3), so a turn of the agent that ends now has not
    /// finished: Claude Code wakes it when they end. One that only waits on its own background
    /// launch does not count, as a background shell task of the agent's does not, nor does an
    /// idle teammate (D20.3).
    fn delegating(&self) -> bool {
        self.subagents
            .iter()
            .any(|s| s.state != AgentState::Idle && !self.waiting.contains(&s.id))
    }

    fn displayed(&self) -> AgentState {
        // An idle teammate is listed but not at work (D20.3).
        let at_work = self.subagents.iter().any(|s| s.state != AgentState::Idle);
        let with = at_work.then_some(AgentState::WithSubagents);
        self.subagents
            .iter()
            .map(|s| s.state)
            .chain(with)
            .fold(self.state, Ord::max)
    }

    /// Applies `update`; when the displayed state changed, the agent is seen only if it waits
    /// for you while watched (hive.md item 5, 15.6),
    /// or was made to wait for you `quiet`ly (an interrupt), or waits for you while a
    /// subagent is still in its turn (13.3: it has not finished; Claude Code wakes it when
    /// they end). That change alerts (2.4): it finished, or it waits for the user (a pending
    /// state); an interrupt or a turn ended with subagents still at work never does. A later
    /// `Stop` with none at work gives the alert held back, even if nothing shown changes (a wake
    /// that only answers in text sends no other hook).
    /// What a person asked of it (36.9) ends with the change; a reminder only when it worked, or
    /// asks for something else (a dialog, an error), so it outlives an idle notice or a dialog
    /// the user declined.
    /// A state that changed (the displayed one, or a subagent's) begins at `now`.
    fn changed(
        &mut self,
        id: &str,
        now: Instant,
        quiet: bool,
        update: impl FnOnce(&mut Self),
    ) -> Option<Control> {
        let before = self.message(id);
        let was = self.displayed();
        let subagents: HashMap<String, AgentState> = self
            .subagents
            .iter()
            .map(|s| (s.id.clone(), s.state))
            .collect();
        update(self);
        self.forget_answered();
        self.follow_dialogs(now);
        self.stuck = self.stuck_now(now);
        // A turn that ended after it, whose prompt came late, is no stop either.
        let rests = matches!(self.state, AgentState::Error | AgentState::WaitingYou);
        self.stopped = self.stopped.take().filter(|_| rests && !self.turn_ended);
        let shown = self.displayed();
        let wall = self.wall(now);
        let mut alert = None;
        let late = std::mem::take(&mut self.turn_ended) && self.held && !self.delegating();
        if shown != was || late {
            let busy = matches!(was, AgentState::Working | AgentState::WithSubagents);
            let waits = shown == AgentState::WaitingYou;
            let finished = (busy || late) && waits;
            self.interrupted = quiet && waits;
            let early = waits && self.delegating();
            self.held = early && !quiet;
            self.seen_by_all = self.interrupted || early;
            self.seen = self.seen_by_all || self.watched && waits;
            self.seen_by = (self.watchers.iter()).filter(|_| waits).cloned().collect();
            self.since_ms = wall;
            let stays = self.quiet() && !late;
            (self.marks).retain(|_, mark| stays && matches!(mark, Mark::Remind { .. }));
            // One expression: every instantiation of `changed` runs each of its lines.
            alert = if finished {
                Some(Alert::Finished)
            } else {
                Alert::entering(shown)
            }
            .filter(|_| !self.interrupted && !early);
        }
        for sub in &mut self.subagents {
            if subagents.get(&sub.id) != Some(&sub.state) {
                sub.since_ms = wall;
            }
        }
        let after = self.status(id, alert);
        (after != before).then_some(after)
    }
}

/// The worktrees a live subagent of `agents` works in as its own (#22), where none of `agents`
/// runs and none of the human's `terminals` (the worktrees they opened in) is, sorted: the
/// `subagent_worktrees` message.
pub fn subagent_worktrees<'a>(
    agents: impl Iterator<Item = &'a Agent> + Clone,
    terminals: impl Iterator<Item = &'a String>,
) -> Vec<String> {
    let mut placed: HashSet<&String> = agents.clone().filter_map(|a| a.worktree.as_ref()).collect();
    placed.extend(terminals);
    let mut owned: Vec<String> = agents
        .flat_map(Agent::own_worktrees)
        .filter(|w| !placed.contains(w))
        .cloned()
        .collect();
    owned.sort();
    owned.dedup();
    owned
}

/// Keeps the model and the effort a subagent's own event says it runs with (36.18): the model is
/// the subagent's there, not its agent's.
fn runs(sub: &mut SubagentState, event: &AgentEvent) {
    let said = Running::of(&event.raw);
    sub.effort = effort_after(event, said.effort, sub.effort);
    if said.model.is_some() {
        sub.model = said.model;
    }
}

/// Keeps the activity an event brings; a new prompt, the end of a turn, a session or a
/// subagent clears it. A turn that ends with background tasks still running says how many.
fn follow(activity: &mut Option<String>, event: &AgentEvent) {
    match event.kind {
        EventKind::TurnFinished => *activity = background(&event.raw),
        EventKind::PromptSubmitted
        | EventKind::TurnFailed { .. }
        | EventKind::SessionEnded { .. }
        | EventKind::SubagentStopped
        | EventKind::TeammateIdled => *activity = None,
        _ => {
            if let Some(doing) = &event.activity {
                *activity = Some(doing.clone());
            }
        }
    }
}

/// "N background tasks" for the `background_tasks` a `Stop` lists, when there are any.
fn background(raw: &Value) -> Option<String> {
    match raw.get("background_tasks").and_then(Value::as_array)?.len() {
        0 => None,
        1 => Some("1 background task".to_owned()),
        n => Some(format!("{n} background tasks")),
    }
}

/// The three dialog states: the user has to decide.
fn dialog(state: AgentState) -> bool {
    matches!(
        state,
        AgentState::WaitingPermission | AgentState::WaitingPlan | AgentState::WaitingAnswer
    )
}

/// The dialog a tool opens by being called: a question, or a plan to approve.
fn asks(tool: &Option<String>) -> Option<AgentState> {
    match tool.as_deref() {
        Some("AskUserQuestion") => Some(AgentState::WaitingAnswer),
        Some("ExitPlanMode") => Some(AgentState::WaitingPlan),
        _ => None,
    }
}

/// Why a turn failed (`StopFailure`'s `error`), when it is a cause that stops other agents too
/// (36.11): never the agent's own request, nor a word Hive does not know.
fn stop_reason(error: Option<&str>) -> Option<StopReason> {
    serde_json::from_value(Value::from(error?)).ok()
}

/// The background task a `PostToolUse` started: `backgroundTaskId` (Bash
/// `run_in_background`), `taskId` (`Monitor`) or `agentId` (an `Agent`) in its `tool_response`.
fn launch(raw: &Value) -> Option<String> {
    let response = raw.get("tool_response")?;
    ["backgroundTaskId", "taskId", "agentId"]
        .iter()
        .find_map(|k| response.get(k).and_then(Value::as_str))
        .filter(|id| id.len() <= MAX_ID)
        .map(str::to_owned)
}

/// The table: which state an event leads to from `current`; `None` leaves it as it is.
/// `PostToolUseFailure` (`ToolFailed`) is routine and means working, never error. A question
/// or a plan opens with its tool call, and the late `permission_prompt` reminder does not
/// turn it into a permission.
fn state_of(kind: &EventKind, current: AgentState) -> Option<AgentState> {
    use AgentState::*;
    use Notification as N;
    Some(match kind {
        EventKind::SessionStarted | EventKind::TeammateIdled => Idle,
        EventKind::ToolStarted { tool } => asks(tool).unwrap_or(Working),
        EventKind::PermissionRequested { tool } => asks(tool).unwrap_or(WaitingPermission),
        EventKind::PromptSubmitted
        | EventKind::ToolFinished { .. }
        | EventKind::ToolFailed { .. }
        | EventKind::SubagentStarted
        | EventKind::CompactStarted
        | EventKind::Notification {
            notification: N::ElicitationComplete | N::ElicitationResponse | N::QuotaAutoResumeFired,
        } => Working,
        EventKind::Notification {
            notification: N::PermissionPrompt,
        } if current == WaitingAnswer || current == WaitingPlan => return None,
        EventKind::Notification {
            notification: N::PermissionPrompt,
        } => WaitingPermission,
        EventKind::ElicitationRequested
        | EventKind::Notification {
            notification: N::ElicitationDialog | N::ElicitationUrlDialog | N::AgentNeedsInput,
        } => WaitingAnswer,
        EventKind::TurnFinished
        | EventKind::Notification {
            notification: N::IdlePrompt | N::QuotaAutoResumeStale | N::QuotaAutoResumeDisabled,
        } => WaitingYou,
        EventKind::TurnFailed { .. } => Error,
        EventKind::SessionEnded { .. } => Ended,
        EventKind::SubagentStopped
        | EventKind::CompactFinished
        | EventKind::Notification {
            notification: N::Other(_),
        }
        | EventKind::WorktreeCreated { .. }
        | EventKind::WorktreeRemoved { .. }
        | EventKind::Other { .. } => return None,
    })
}

#[cfg(test)]
impl Agent {
    /// A working agent on `channel`, for other modules' tests.
    pub fn working(channel: u32, now: Instant) -> Self {
        let mut agent = Self::new(channel, now, 0);
        agent.state = AgentState::Working;
        agent
    }

    /// How many background commands it lists, for other modules' tests.
    pub fn background_count(&self) -> usize {
        self.background.listed().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::{Adapter, ClaudeCode};
    use AgentState::*;
    use hive_protocol::Effort;
    use serde_json::json;

    /// The `agents.silence_secs` default.
    const SILENCE: Duration = Duration::from_secs(5);

    /// A hook call as Claude Code sends it; `agent` makes it a subagent's.
    fn hook(name: &str, agent: Option<&str>, extra: serde_json::Value) -> AgentEvent {
        let mut payload = json!({"session_id": "s", "agent_type": "Explore"});
        if let Some(agent) = agent {
            payload["agent_id"] = agent.into();
        }
        for (k, v) in extra.as_object().unwrap() {
            payload[k] = v.clone();
        }
        ClaudeCode.translate(name, Some("1".into()), payload)
    }

    impl Agent {
        /// `apply` for events whose cwd is in no worktree.
        fn feed(&mut self, id: &str, event: &AgentEvent, now: Instant) -> Option<Control> {
            self.apply(id, event, 0, now, &|_| None)
        }
    }

    fn notification(kind: &str) -> AgentEvent {
        hook("Notification", None, json!({"notification_type": kind}))
    }

    fn shown(agent: &Agent) -> (AgentState, Vec<(String, AgentState)>) {
        let subs = agent.subagents.iter().map(|s| (s.id.clone(), s.state));
        (agent.displayed(), subs.collect())
    }

    fn after(event: &AgentEvent) -> AgentState {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", event, now);
        shown(&agent).0
    }

    /// 37.9: a pattern with a folder is read from the worktree of whoever does it.
    #[test]
    fn an_alert_rule_reads_paths_from_the_agents_folder_or_its_subagents() {
        let now = Instant::now();
        let rules = hive_protocol::AlertRules(json!([
            {"name": "Src", "when": "file", "pattern": "src/a"},
            {"name": "Failing", "when": "failures", "count": 2},
        ]));
        let rules = crate::rules::active(&rules, None);
        // The worktrees of `/r` are its folders of one letter; elsewhere there is none.
        let place = |cwd: &str| {
            let name = cwd.strip_prefix("/r/")?;
            (name.len() == 1).then(|| cwd.to_owned())
        };
        let mut agent = Agent::new(1, now, 0);
        let mut secs = 0;
        // Each later than the last, so no alert holds the next back.
        let mut met = |agent: &mut Agent, name: &str, who, extra: serde_json::Value| {
            secs += 100;
            let now = now + Duration::from_secs(secs);
            let event = hook(name, who, extra);
            agent.apply("s", &event, secs, now, &place);
            let met = agent.rules_met(&rules, &event, now).into_iter();
            met.map(|rule| rule.name).collect::<Vec<_>>()
        };
        let read = |cwd: &str, path: &str| json!({"cwd": cwd, "tool_name": "Read", "tool_input": {"file_path": path}});
        let none: [&str; 0] = [];
        let pre = "PreToolUse";
        // In no worktree: its folder.
        agent.cwd = Some("/else".into());
        let away = read("/else", "/else/src/a");
        assert_eq!(met(&mut agent, pre, None, away), ["Src"]);
        agent.worktree = Some("/r/x".into());
        let own = read("/r/x", "/r/x/src/a");
        assert_eq!(met(&mut agent, pre, None, own), ["Src"]);
        let other = read("/r/x", "/r/y/src/a");
        assert_eq!(met(&mut agent, pre, None, other), none);
        // A subagent in a worktree of its own: there, and in the agent's.
        met(
            &mut agent,
            "SubagentStart",
            Some("a"),
            json!({"cwd": "/r/y"}),
        );
        for (path, want) in [("y", true), ("x", true), ("z", false)] {
            let call = read("/r/y", &format!("/r/{path}/src/a"));
            let found = !met(&mut agent, pre, Some("a"), call).is_empty();
            assert_eq!(found, want, "{path}");
        }
        // The failures of one that is gone go with it: the same id counts from none again.
        let failed = "PostToolUseFailure";
        let bash = || json!({"cwd": "/r/y", "tool_name": "Bash"});
        assert_eq!(met(&mut agent, failed, Some("a"), bash()), none);
        met(&mut agent, "SubagentStop", Some("a"), json!({}));
        assert!(agent.subagents.is_empty());
        met(&mut agent, "SubagentStart", Some("a"), json!({}));
        assert_eq!(met(&mut agent, failed, Some("a"), bash()), none);
        assert_eq!(met(&mut agent, failed, Some("a"), bash()), ["Failing"]);
    }

    /// 37.9: a permission dialog hides the sign and does not end what is stuck, whoever shows it.
    #[test]
    fn a_stuck_rule_does_not_tell_again_after_a_dialog() {
        let start = Instant::now();
        let rules = hive_protocol::AlertRules(json!([{"name": "Stuck", "when": "stuck"}]));
        let rules = crate::rules::active(&rules, None);
        for who in [None, Some("a")] {
            let mut agent = Agent::new(1, start, 0);
            let mut told = Vec::new();
            let mut send = |agent: &mut Agent, name: &str, secs: u64, extra| {
                let now = start + Duration::from_secs(secs);
                agent.apply("s", &hook(name, who, extra), secs, now, &|_| None);
                agent.look_stuck("s", Duration::from_secs(1200), now);
                let met = agent.rules_look(&rules, now).len();
                told.push((agent.stuck.len(), met));
            };
            if who.is_some() {
                send(&mut agent, "SubagentStart", 0, json!({}));
            }
            let same = |id: u64| json!({"tool_name": "Bash", "tool_use_id": id.to_string(), "tool_input": {"command": "make"}});
            for id in 1..=5 {
                send(&mut agent, "PreToolUse", id, same(id));
            }
            send(&mut agent, "PermissionRequest", 70, same(5));
            send(&mut agent, "PostToolUse", 71, same(5));
            assert_eq!(told[told.len() - 3..], [(1, 1), (0, 0), (1, 0)], "{who:?}");
        }
    }

    #[test]
    fn a_new_agent_is_idle_on_its_channel() {
        let agent = Agent::new(3, Instant::now(), 0);
        assert_eq!(agent.channel, 3);
        assert_eq!(shown(&agent), (Idle, vec![]));
    }

    #[test]
    fn events_map_to_states_per_the_table() {
        let tool = json!({"tool_name": "Bash"});
        let table = [
            ("UserPromptSubmit", Working),
            ("PreToolUse", Working),
            ("PostToolUse", Working),
            ("PostToolUseFailure", Working),
            ("PreCompact", Working),
            ("PermissionRequest", WaitingPermission),
            ("Elicitation", WaitingAnswer),
            ("Stop", WaitingYou),
            ("StopFailure", Error),
            ("SessionEnd", Ended),
        ];
        for (name, state) in table {
            assert_eq!(after(&hook(name, None, tool.clone())), state, "{name}");
        }
        let notifications = [
            ("permission_prompt", WaitingPermission),
            ("elicitation_dialog", WaitingAnswer),
            ("elicitation_url_dialog", WaitingAnswer),
            ("agent_needs_input", WaitingAnswer),
            ("elicitation_complete", Working),
            ("elicitation_response", Working),
            ("quota_auto_resume_fired", Working),
            ("idle_prompt", WaitingYou),
            ("quota_auto_resume_stale", WaitingYou),
            ("quota_auto_resume_disabled", WaitingYou),
        ];
        for (kind, state) in notifications {
            assert_eq!(after(&notification(kind)), state, "{kind}");
        }
    }

    #[test]
    fn it_works_while_shown_working_or_with_subagents() {
        let now = Instant::now();
        let works = |events: &[AgentEvent]| {
            let mut agent = Agent::new(1, now, 0);
            for event in events {
                agent.feed("s", event, now);
            }
            agent.works()
        };
        let prompt = hook("UserPromptSubmit", None, json!({}));
        let start = hook("SubagentStart", Some("a"), json!({}));
        let ask = hook("PermissionRequest", None, json!({"tool_name": "Bash"}));
        let stop = hook("Stop", None, json!({}));
        assert!(!works(&[]));
        assert!(works(std::slice::from_ref(&prompt)));
        assert!(works(&[prompt.clone(), start.clone()]));
        assert!(!works(&[start.clone(), stop.clone()]));
        assert!(!works(&[prompt.clone(), start, ask]));
        assert!(!works(&[prompt, stop]));
        assert!(Agent::working(1, now).works());
    }

    /// A tool call as Claude Code sends it (hooks reference), from the agent itself.
    fn call(name: &str, tool: &str, input: serde_json::Value) -> AgentEvent {
        let payload = json!({"tool_name": tool, "tool_input": input, "tool_use_id": "toolu_1"});
        hook(name, None, payload)
    }

    fn question() -> serde_json::Value {
        json!({"questions": [{"question": "Red or blue?", "header": "Colour",
                              "options": [{"label": "red"}, {"label": "blue"}],
                              "multiSelect": false}]})
    }

    #[test]
    fn a_question_and_a_plan_wait_for_the_user_from_their_tool_call() {
        let plan = json!({"plan": "1. Append \"planned\" to notes.txt"});
        let table = [
            ("PreToolUse", "AskUserQuestion", WaitingAnswer),
            ("PermissionRequest", "AskUserQuestion", WaitingAnswer),
            ("PreToolUse", "ExitPlanMode", WaitingPlan),
            ("PermissionRequest", "ExitPlanMode", WaitingPlan),
            ("PostToolUse", "AskUserQuestion", Working),
            ("PostToolUse", "ExitPlanMode", Working),
        ];
        for (name, tool, state) in table {
            let input = if tool == "ExitPlanMode" {
                plan.clone()
            } else {
                question()
            };
            assert_eq!(after(&call(name, tool, input)), state, "{name} {tool}");
        }
        // The late reminder does not make a question or a plan a permission.
        let now = Instant::now();
        let dialogs = [
            ("AskUserQuestion", WaitingAnswer, "Asking a question"),
            ("ExitPlanMode", WaitingPlan, "Plan ready for approval"),
        ];
        for (tool, state, doing) in dialogs {
            let mut agent = Agent::new(1, now, 0);
            agent.feed("s", &call("PreToolUse", tool, question()), now);
            let reminder = notification("permission_prompt");
            assert_eq!(agent.feed("s", &reminder, now), None, "{tool}");
            assert_eq!(shown(&agent).0, state);
            assert_eq!(activities(&agent).0, Some(doing));
            // Answered: it works again.
            agent.feed("s", &call("PostToolUse", tool, question()), now);
            assert_eq!(shown(&agent).0, Working);
        }
        // A permission already asked is asked again by the reminder, as a permission.
        let mut agent = Agent::new(1, now, 0);
        agent.feed(
            "s",
            &call("PreToolUse", "Bash", json!({"command": "rm x"})),
            now,
        );
        agent.feed("s", &notification("permission_prompt"), now);
        assert_eq!(shown(&agent).0, WaitingPermission);
        // A subagent's question shows on its agent (most urgent wins), and its reminder too.
        agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), now);
        let ask = json!({"tool_name": "AskUserQuestion", "tool_input": question()});
        agent.feed("s", &hook("PreToolUse", Some("a"), ask), now);
        agent.feed("s", &hook("PostToolUse", None, json!({})), now);
        let reminder = hook(
            "Notification",
            Some("a"),
            json!({"notification_type": "permission_prompt"}),
        );
        assert_eq!(agent.feed("s", &reminder, now), None);
        assert_eq!(
            shown(&agent),
            (WaitingAnswer, vec![("a".into(), WaitingAnswer)])
        );
    }

    #[test]
    fn the_dialogs_rank_permission_then_plan_then_answer() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.feed(
            "s",
            &hook("StopFailure", None, json!({"error": "rate_limit"})),
            now,
        );
        let ask = |sub, tool| {
            let input = json!({"tool_name": tool, "tool_input": {}});
            hook("PermissionRequest", Some(sub), input)
        };
        agent.feed("s", &ask("a", "AskUserQuestion"), now);
        assert_eq!(shown(&agent).0, WaitingAnswer);
        agent.feed("s", &ask("b", "ExitPlanMode"), now);
        assert_eq!(shown(&agent).0, WaitingPlan);
        agent.feed("s", &ask("c", "Bash"), now);
        assert_eq!(shown(&agent).0, WaitingPermission);
        assert!(pending(&agent));
    }

    #[test]
    fn the_group_of_someone_no_longer_listed_is_forgotten() {
        let now = Instant::now();
        let mut agent = Agent::working(1, now);
        agent.forget_people(&|_| false);
        let failed = hook("StopFailure", None, json!({"error": "rate_limit"}));
        agent.feed("s", &failed, now);
        let mut bursts = crate::bursts::Bursts::default();
        let cause = agent.cause().unwrap();
        let bob = Some("bob".to_owned());
        let groups = [None, bob.clone()].map(|who| (who.clone(), bursts.join(who, &cause, 1, 5)));
        agent.grouped(HashMap::from(groups));
        agent.forget_people(&|login| login == "bob");
        assert!(agent.group(&bob).is_some());
        // So is it while its closed terminal is held (36.20), someone else in the group.
        let others = [None, bob.clone()].map(|who| bursts.join(who, &cause, 2, 6));
        agent.leave_groups();
        assert!(agent.group(&bob).is_none() && agent.group(&None).is_none());
        agent.forget_people(&|_| false);
        assert!(!agent.back_in_groups());
        assert!(agent.group(&bob).is_none() && agent.group(&None).is_some());
        agent.grouped(HashMap::from(
            [bob.clone()].map(|who| (who, others[1].clone())),
        ));
        agent.forget_people(&|_| false);
        assert!(agent.group(&bob).is_none());
    }

    #[test]
    fn a_failure_that_stops_others_is_its_cause_until_it_works_or_asks() {
        let now = Instant::now();
        let failed = |error: Value| hook("StopFailure", None, json!({ "error": error }));
        let after = |events: &[AgentEvent]| {
            let mut agent = Agent::working(1, now);
            agent.claude_dir = Some("/work".into());
            for event in events {
                agent.feed("s", event, now);
            }
            agent
        };
        let reason = |events: &[AgentEvent]| {
            let cause = after(events).cause();
            cause.map(|cause| {
                assert_eq!(cause.account.as_deref(), Some("/work"));
                cause.reason
            })
        };
        // The causes of an account or the service, by the words Claude Code uses.
        let causes = [
            ("rate_limit", StopReason::RateLimit),
            ("authentication_failed", StopReason::AuthenticationFailed),
            ("oauth_org_not_allowed", StopReason::OauthOrgNotAllowed),
            ("account_on_hold", StopReason::AccountOnHold),
            ("billing_error", StopReason::BillingError),
            ("server_error", StopReason::ServerError),
            ("cloud_credential_error", StopReason::CloudCredentialError),
        ];
        for (error, want) in causes {
            assert_eq!(reason(&[failed(json!(error))]), Some(want), "{error}");
        }
        // The agent's own, one Hive does not know, none.
        for own in [
            "unknown",
            "invalid_request",
            "max_output_tokens",
            "model_not_found",
            "x",
        ] {
            assert_eq!(reason(&[failed(json!(own))]), None, "{own}");
        }
        assert_eq!(reason(&[failed(Value::Null)]), None);
        let limit = || failed(json!("rate_limit"));
        let limited = Some(StopReason::RateLimit);
        // Told to wait for you by a notice, it is still stopped.
        assert_eq!(reason(&[limit(), notification("idle_prompt")]), limited);
        // It says it failed (36.13), whatever the cause, as long as nothing else happened.
        let own = || failed(json!("invalid_request"));
        let says = |events: &[AgentEvent]| {
            let message = after(events).message("s");
            matches!(message, Control::AgentState { failed: true, .. })
        };
        assert!(says(&[own()]) && says(&[limit()]));
        assert!(says(&[own(), notification("idle_prompt")]));
        assert!(!says(&[]) && !says(&[notification("idle_prompt")]));
        let idle = notification("idle_prompt");
        for name in ["UserPromptSubmit", "PermissionRequest", "Stop"] {
            let then = hook(name, None, json!({}));
            assert!(!says(&[own(), idle.clone(), then]), "{name}");
        }
        // Another failure of one that failed already changes nothing.
        let server = || failed(json!("server_error"));
        assert_eq!(reason(&[limit(), server()]), limited);
        assert_eq!(reason(&[failed(json!("x")), limit()]), None);
        // It works, asks, or ended a turn since: no more; a new failure is a new cause.
        for name in ["UserPromptSubmit", "PermissionRequest", "Stop"] {
            assert_eq!(
                reason(&[limit(), hook(name, None, json!({}))]),
                None,
                "{name}"
            );
        }
        let prompt = hook("UserPromptSubmit", None, json!({}));
        assert_eq!(
            reason(&[limit(), prompt, server()]),
            Some(StopReason::ServerError)
        );
        // A subagent's question over it is what shows; answered, the stop shows again.
        let ask = hook("PermissionRequest", Some("a"), json!({}));
        let mut asks = after(&[limit(), ask]);
        assert_eq!(asks.cause(), None);
        asks.feed("s", &hook("SessionEnd", Some("a"), json!({})), now);
        assert!(asks.cause().is_some());
        // A teammate's failure is not the agent's own.
        let idle = hook("TeammateIdle", Some("t"), json!({}));
        let start = hook("SubagentStart", Some("t"), json!({}));
        let theirs = hook("StopFailure", Some("t"), json!({"error": "rate_limit"}));
        let agent = after(&[start, idle, theirs]);
        assert_eq!((shown(&agent).0, agent.cause()), (Error, None));
    }

    /// The field `name` of an `agent_state`, as it is sent; `None` when null or left out.
    fn field<T: serde::de::DeserializeOwned>(message: &Control, name: &str) -> Option<T> {
        let sent = serde_json::to_value(message).unwrap();
        assert_eq!(sent["type"], "agent_state");
        serde_json::from_value(sent[name].clone()).unwrap()
    }

    /// What the agent's message says is asked.
    fn asked(agent: &Agent) -> Option<String> {
        field(&agent.message("s"), "asks")
    }

    /// A permission for `command`, of the agent or of its subagent.
    fn permission(sub: Option<&str>, command: &str) -> AgentEvent {
        let input = json!({"command": command, "description": "Described"});
        let call = json!({"tool_name": "Bash", "tool_input": input});
        hook("PermissionRequest", sub, call)
    }

    fn asking_for(sub: Option<&str>, text: &str) -> AgentEvent {
        let input = json!({"questions": [{"question": text}]});
        let call = json!({"tool_name": "AskUserQuestion", "tool_input": input});
        hook("PreToolUse", sub, call)
    }

    /// The question and the alert of a message sent.
    fn sent_asks(sent: Option<Control>) -> (Option<String>, Option<Alert>) {
        let sent = sent.unwrap();
        (field(&sent, "asks"), field(&sent, "alert"))
    }

    #[test]
    fn a_dialog_says_what_it_asks_until_the_agent_leaves_it() {
        let now = Instant::now();
        let plan = json!({"tool_name": "ExitPlanMode", "tool_input": {"plan": "Do it"}});
        let dialogs = [
            (permission(None, "make deploy"), "make deploy"),
            (asking_for(None, "Red?"), "Red?"),
            (hook("PreToolUse", None, plan), "Do it"),
            (
                hook("Elicitation", None, json!({"message": "Name?"})),
                "Name?",
            ),
        ];
        let answers = [
            hook("PostToolUse", None, json!({"tool_name": "Bash"})),
            hook("UserPromptSubmit", None, json!({})),
            hook("Stop", None, json!({})),
            hook("StopFailure", None, json!({})),
            notification("elicitation_response"),
            notification("idle_prompt"),
        ];
        for (dialog, text) in &dialogs {
            for answer in &answers {
                let mut agent = Agent::new(1, now, 0);
                assert_eq!(asked(&agent), None);
                let sent = sent_asks(agent.feed("s", dialog, now));
                assert_eq!(sent, (Some((*text).to_owned()), Some(Alert::Action)));
                // The late reminder and an event that changes no state keep it.
                agent.feed("s", &notification("permission_prompt"), now);
                agent.feed("s", &notification("auth_success"), now);
                agent.feed("s", &hook("PostCompact", None, json!({})), now);
                assert_eq!(asked(&agent).as_deref(), Some(*text));
                agent.feed("s", answer, now);
                assert_eq!(asked(&agent), None, "{text} {:?}", answer.kind);
                assert!(agent.asks.is_empty());
            }
            // Interrupted: declined, it is not asked any more.
            let mut agent = Agent::new(1, now, 0);
            agent.feed("s", dialog, now);
            agent.interrupt("s", now);
            assert_eq!(asked(&agent), None);
        }
    }

    #[test]
    fn a_new_dialog_replaces_what_the_last_one_asked() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &permission(None, "make a"), now);
        // The same state, another question: sent, with no alert.
        let sent = agent.feed("s", &permission(None, "make b"), now);
        assert_eq!(sent_asks(sent), (Some("make b".into()), None));
        // A dialog whose text is missing does not show the last one's.
        let blank = hook("PermissionRequest", None, json!({"tool_name": "\u{200B}"}));
        agent.feed("s", &blank, now);
        assert_eq!((shown(&agent).0, asked(&agent)), (WaitingPermission, None));
        // Nor does another kind of dialog known by its notification only.
        agent.feed("s", &permission(None, "make c"), now);
        agent.feed("s", &notification("agent_needs_input"), now);
        assert_eq!((shown(&agent).0, asked(&agent)), (WaitingAnswer, None));
    }

    #[test]
    fn a_question_that_arrives_late_does_not_replace_the_later_one() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        let at = |agent: &mut Agent, event: &AgentEvent, sent| {
            agent.apply("s", event, sent, now, &|_| None)
        };
        at(&mut agent, &permission(None, "make b"), 20);
        assert_eq!(at(&mut agent, &permission(None, "make a"), 10), None);
        assert_eq!(asked(&agent).as_deref(), Some("make b"));
        at(&mut agent, &permission(Some("a"), "sub b"), 20);
        assert_eq!(at(&mut agent, &permission(Some("a"), "sub a"), 10), None);
        let done = hook("PostToolUse", None, json!({"tool_name": "Bash"}));
        at(&mut agent, &done, 21);
        assert_eq!(asked(&agent).as_deref(), Some("sub b"));
    }

    #[test]
    fn the_question_shown_is_that_of_the_state_shown_the_agents_own_first() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &asking_for(None, "Red?"), now);
        // A subagent's permission is more urgent: its state shows, and so does its question.
        agent.feed("s", &permission(Some("a"), "make a"), now);
        agent.feed("s", &permission(Some("b"), "make b"), now);
        assert_eq!(asked(&agent).as_deref(), Some("make a"));
        // Answered, the next one's.
        let done = hook("PostToolUse", Some("a"), json!({"tool_name": "Bash"}));
        assert!(agent.feed("s", &done, now).is_some());
        assert_eq!(asked(&agent).as_deref(), Some("make b"));
        // One that leaves takes its question with it: the agent's own again.
        agent.feed("s", &hook("SubagentStop", Some("b"), json!({})), now);
        assert_eq!(asked(&agent).as_deref(), Some("Red?"));
        assert_eq!(agent.asks.len(), 1);
        // The reminder of a subagent's dialog names no subagent: the agent waits too, with no
        // text of its own.
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &permission(Some("b"), "make b"), now);
        agent.feed("s", &notification("permission_prompt"), now);
        assert_eq!(asked(&agent).as_deref(), Some("make b"));
        // Its own first, once it has one.
        agent.feed("s", &permission(None, "make own"), now);
        assert_eq!(asked(&agent).as_deref(), Some("make own"));
    }

    #[test]
    fn the_wait_of_a_question_is_that_of_its_own_dialog() {
        let start = Instant::now();
        let at = |secs| start + Duration::from_secs(secs);
        let mut agent = Agent::new(1, start, 0);
        // The question shown and since when, with since when the state shown lasts.
        let waits = |agent: &Agent| {
            let sent = agent.message("s");
            let since: [Option<u64>; 2] = [field(&sent, "asks_since_ms"), field(&sent, "since_ms")];
            (asked(agent).unwrap_or_default(), since)
        };
        let says = |text: &str, asked: Option<u64>, state| (text.to_owned(), [asked, Some(state)]);
        assert_eq!(waits(&agent), says("", None, 0));
        agent.feed("s", &permission(Some("a"), "make a"), at(1));
        assert_eq!(waits(&agent), says("make a", Some(1_000), 1_000));
        agent.feed("s", &permission(Some("b"), "make b"), at(9));
        assert_eq!(waits(&agent), says("make a", Some(1_000), 1_000));
        // a's answered: b's has waited since it came, the state since a's did.
        let done = hook("PostToolUse", Some("a"), json!({"tool_name": "Bash"}));
        agent.feed("s", &done, at(10));
        assert_eq!(waits(&agent), says("make b", Some(9_000), 1_000));
        // The agent's own comes first, then another in the same state.
        agent.feed("s", &permission(None, "make c"), at(20));
        assert_eq!(waits(&agent), says("make c", Some(20_000), 1_000));
        agent.feed("s", &permission(None, "make d"), at(30));
        assert_eq!(waits(&agent), says("make d", Some(30_000), 1_000));
        // Its late reminder, or the same dialog's second event, does not start it again.
        agent.feed("s", &notification("permission_prompt"), at(36));
        agent.feed("s", &permission(None, "make d"), at(37));
        assert_eq!(waits(&agent), says("make d", Some(30_000), 1_000));
        // Answered and asked again, it is a new one.
        agent.feed("s", &hook("Stop", None, json!({})), at(40));
        agent.feed("s", &permission(None, "make d"), at(41));
        assert_eq!(waits(&agent), says("make d", Some(41_000), 1_000));
    }

    #[test]
    fn at_most_one_question_is_kept_for_the_agent_and_each_listed_subagent() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &permission(None, "make"), now);
        for i in 0..=MAX_SUBAGENTS {
            agent.feed("s", &permission(Some(&format!("n{i}")), "make"), now);
        }
        assert_eq!(agent.asks.len(), MAX_SUBAGENTS + 1);
        agent.feed("s", &hook("SessionEnd", None, json!({})), now);
        assert!(!agent.asks.contains_key(&None));
    }

    #[test]
    fn a_compaction_gives_back_the_dialog_with_what_it_asks() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &permission(None, "make deploy"), now);
        agent.feed("s", &hook("PreCompact", None, json!({})), now);
        assert_eq!((shown(&agent).0, asked(&agent)), (Working, None));
        // A subagent's dialog meanwhile shows its own, not the one set aside.
        agent.feed("s", &permission(Some("a"), "make a"), now);
        assert_eq!(asked(&agent).as_deref(), Some("make a"));
        agent.feed("s", &hook("SubagentStop", Some("a"), json!({})), now);
        agent.feed("s", &hook("PostCompact", None, json!({})), now);
        assert_eq!(asked(&agent).as_deref(), Some("make deploy"));
        // Another event ends the compaction, and the dialog with it.
        agent.feed("s", &hook("PreCompact", None, json!({})), now);
        agent.feed("s", &hook("UserPromptSubmit", None, json!({})), now);
        assert!(agent.asks.is_empty());
    }

    /// Whether the message says the agent, then its first subagent, looks stuck.
    fn stuck(sent: &Control) -> [Option<Stuck>; 2] {
        let subagents: Vec<SubagentState> = field(sent, "subagents").unwrap();
        let first = subagents.into_iter().next();
        [field(sent, "stuck"), first.and_then(|sub| sub.stuck)]
    }

    /// Feeds the start of the same command `times` times, by the agent or a subagent.
    fn again(agent: &mut Agent, sub: Option<&str>, times: usize, now: Instant) -> Control {
        let call = json!({"tool_name": "Bash", "tool_input": {"command": "make"}});
        let call = hook("PreToolUse", sub, call);
        for _ in 0..times {
            agent.feed("s", &call, now);
        }
        agent.message("s")
    }

    #[test]
    fn an_agent_that_repeats_itself_looks_stuck_until_it_stops_doing_so() {
        let start = Instant::now();
        let mut agent = Agent::new(1, start, 0);
        assert_eq!(stuck(&again(&mut agent, None, 4, start))[0], None);
        let (tool, times, secs) = ("Bash".to_owned(), 5, 180);
        let sign = Some(Stuck::Repeating { tool, times, secs });
        let sent = again(&mut agent, None, 1, start);
        assert_eq!(stuck(&sent)[0], sign);
        // It only informs: nothing pending, nothing alerts.
        assert_eq!(agent.stuck().get(&None), sign.as_ref());
        assert_eq!(agent.stuck().len(), 1);
        assert_eq!(field(&sent, "pending"), Some(false));
        assert_eq!(field::<Alert>(&sent, "alert"), None);
        assert!(!field::<bool>(&sent, "notify").unwrap());
        // On a dialog it says that instead, and again once back at work.
        let asks = agent.feed("s", &asking_for(None, "make"), start).unwrap();
        assert_eq!(stuck(&asks)[0], None);
        let back = hook("PreToolUse", None, json!({"tool_name": "Read"}));
        let sent = agent.feed("s", &back, start).unwrap();
        assert_eq!(stuck(&sent)[0], sign);
        // Time alone clears it, in one message.
        let long = Duration::from_secs(1200);
        let second = Duration::from_secs(1);
        assert_eq!(agent.look_stuck("s", long, start + 179 * second), None);
        let sent = agent.look_stuck("s", long, start + 180 * second).unwrap();
        assert_eq!(stuck(&sent), [None, None]);
        assert_eq!(agent.look_stuck("s", long, start + 181 * second), None);
    }

    #[test]
    fn a_subagent_looks_stuck_apart_from_its_agent_and_never_in_hive_agents() {
        let start = Instant::now();
        let mut agent = Agent::new(1, start, 0);
        again(&mut agent, None, 4, start);
        let sent = again(&mut agent, Some("a"), 5, start);
        let [own, subs] = stuck(&sent);
        assert_eq!(own, None);
        assert!(matches!(subs, Some(Stuck::Repeating { times: 5, .. })));
        assert_eq!(agent.listed("s").subagents[0].stuck, None);
        // It leaves with its sign.
        let gone = agent.feed("s", &hook("SubagentStop", Some("a"), json!({})), start);
        assert_eq!(stuck(&gone.unwrap()), [None, None]);
    }

    #[test]
    fn a_long_command_shows_by_time_alone_and_goes_with_its_turn() {
        let start = Instant::now();
        let minute = Duration::from_secs(60);
        let mut agent = Agent::new(1, start, 1000);
        again(&mut agent, None, 1, start + minute);
        // Unknown until the daemon says how long is long.
        again(&mut agent, None, 0, start + 1000 * minute);
        let long = 20 * minute;
        assert_eq!(agent.look_stuck("s", long, start + 20 * minute), None);
        let sent = agent.look_stuck("s", long, start + 21 * minute).unwrap();
        let (tool, since_ms) = ("Bash".to_owned(), 61_000);
        assert_eq!(stuck(&sent)[0], Some(Stuck::Long { tool, since_ms }));
        assert_eq!(field::<Alert>(&sent, "alert"), None);
        // A longer time set clears it, a shorter one brings it back.
        let sent = agent.look_stuck("s", 60 * minute, start + 22 * minute);
        assert_eq!(stuck(&sent.unwrap())[0], None);
        assert!(agent.look_stuck("s", long, start + 22 * minute).is_some());
        let sent = agent.interrupt("s", start + 23 * minute).unwrap();
        assert_eq!(stuck(&sent)[0], None);
        assert_eq!(agent.look_stuck("s", long, start + 60 * minute), None);
    }

    #[test]
    fn the_record_follows_the_dialogs_and_how_a_turn_was_cut() {
        use crate::spans::{Span, What};
        let start = Instant::now();
        let second = Duration::from_secs(1);
        let mut agent = Agent::new(1, start, 0);
        again(&mut agent, None, 1, start);
        agent.feed("s", &permission(None, "make"), start + second);
        agent.feed("s", &permission(Some("a"), "make"), start + 2 * second);
        let ends = |agent: &Agent, who: Option<&str>| -> Vec<_> {
            let secs = |span: &Span| span.end.map(|end| (end.at.ms / 1000, end.outcome));
            let of = agent.spans().of(who);
            of.map(|span| (span.what.clone(), span.start.ms / 1000, secs(span)))
                .filter(|(what, ..)| !matches!(what, What::Call(_)))
                .collect()
        };
        let waits = What::Waiting(WaitingPermission);
        let turn = |name: Option<&str>| What::Turn {
            name: name.map(str::to_owned),
            prompted: false,
        };
        let own = [(turn(None), 0, None), (waits.clone(), 1, None)];
        assert_eq!(ends(&agent, None), own);
        // The subagent's dialog alone: nothing began a turn of its own.
        assert_eq!(ends(&agent, Some("a")), [(waits.clone(), 2, None)]);
        agent.interrupt("s", start + 5 * second);
        let cut = Some((5, Outcome::Interrupted));
        let given_up = Some((5, Outcome::Unfinished));
        let own = [(turn(None), 0, cut), (waits.clone(), 1, given_up)];
        assert_eq!(ends(&agent, None), own);
        assert_eq!(ends(&agent, Some("a")), [(waits, 2, given_up)]);
        // Silence gives up on the turn, until it speaks again.
        again(&mut agent, None, 1, start + 6 * second);
        agent.reconcile("s", SILENCE, start, start + 20 * second);
        let last = |agent: &Agent| ends(agent, None).pop().unwrap();
        let silent = Some((20, Outcome::Unfinished));
        assert_eq!(last(&agent), (turn(None), 6, silent));
        again(&mut agent, None, 1, start + 21 * second);
        assert_eq!(last(&agent), (turn(None), 6, None));
        // Two turns, three calls and the wait: it began no third turn.
        assert_eq!(agent.spans().of(None).count(), 6);
    }

    #[test]
    fn what_is_asked_is_not_in_what_hive_agents_prints() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &permission(None, "deploy --token MARKER"), now);
        agent.feed("s", &permission(Some("a"), "deploy --token MARKER"), now);
        assert!(asked(&agent).unwrap().contains("MARKER"));
        let listed = agent.listed("s");
        assert!(!serde_json::to_string(&listed).unwrap().contains("MARKER"));
        assert_eq!(listed.activity.as_deref(), Some("Described"));
    }

    #[test]
    fn a_compaction_works_then_gives_back_what_it_interrupted() {
        let now = Instant::now();
        let pre = |trigger| {
            hook(
                "PreCompact",
                None,
                json!({"trigger": trigger, "custom_instructions": ""}),
            )
        };
        let post = |trigger| hook("PostCompact", None, json!({"trigger": trigger}));
        // Mid-turn (auto): working on the same tool call afterwards.
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &tool("PreToolUse", None, "Run tests"), now);
        agent.feed("s", &pre("auto"), now);
        assert_eq!(
            (shown(&agent).0, activities(&agent).0),
            (Working, Some("Compacting"))
        );
        // A second `PreCompact` keeps what the first one interrupted.
        agent.feed("s", &pre("auto"), now);
        agent.feed("s", &post("auto"), now);
        assert_eq!(
            (shown(&agent).0, activities(&agent).0),
            (Working, Some("Run tests"))
        );
        // `/compact` after a turn: waiting for you again, without an activity.
        agent.feed("s", &hook("Stop", None, json!({})), now);
        agent.feed("s", &pre("manual"), now);
        assert_eq!(shown(&agent).0, Working);
        assert!(agent.feed("s", &post("manual"), now).is_some());
        assert_eq!((shown(&agent).0, activities(&agent).0), (WaitingYou, None));
        // Without its start (or after another event), its end changes nothing.
        assert_eq!(agent.feed("s", &post("manual"), now), None);
        agent.feed("s", &pre("manual"), now);
        agent.feed("s", &hook("Stop", None, json!({})), now);
        agent.feed("s", &hook("UserPromptSubmit", None, json!({})), now);
        assert_eq!(agent.feed("s", &post("manual"), now), None);
        assert_eq!(shown(&agent).0, Working);
        // A subagent's compaction works, and its end leaves it so.
        agent.feed(
            "s",
            &hook("PreCompact", Some("a"), json!({"trigger": "auto"})),
            now,
        );
        agent.feed(
            "s",
            &hook("PostCompact", Some("a"), json!({"trigger": "auto"})),
            now,
        );
        assert_eq!(shown(&agent).1, [("a".into(), Working)]);
        assert_eq!(activities(&agent).1, [Some("Compacting")]);
    }

    #[test]
    fn a_turn_that_leaves_background_tasks_running_says_how_many() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &tool("PreToolUse", None, "Run server"), now);
        let tasks = |n: usize| {
            let live: Vec<String> = (0..n).map(|i| format!("b{i}")).collect();
            let live: Vec<&str> = live.iter().map(String::as_str).collect();
            stop_with("Stop", None, &live)
        };
        agent.feed("s", &tasks(2), now);
        assert_eq!(
            (shown(&agent).0, activities(&agent).0),
            (WaitingYou, Some("2 background tasks"))
        );
        assert!(pending(&agent));
        agent.feed("s", &tasks(1), now);
        assert_eq!(activities(&agent).0, Some("1 background task"));
        // A new prompt starts afresh; a turn with none left says nothing.
        agent.feed("s", &hook("UserPromptSubmit", None, json!({})), now);
        assert_eq!(activities(&agent).0, None);
        agent.feed("s", &tasks(3), now);
        agent.feed("s", &tasks(0), now);
        assert_eq!(activities(&agent).0, None);
    }

    #[test]
    fn an_interrupt_waits_for_you_without_alerting() {
        let now = Instant::now();
        for event in [
            hook("PreToolUse", None, json!({})),
            call("PreToolUse", "AskUserQuestion", question()),
            call("PreToolUse", "ExitPlanMode", json!({"plan": "x"})),
            call("PermissionRequest", "Bash", json!({"command": "rm x"})),
        ] {
            let mut agent = Agent::new(1, now, 0);
            agent.feed("s", &event, now);
            assert!(agent.busy(), "{:?}", event.kind);
            let sent = agent.interrupt("s", now + SILENCE);
            assert_eq!(sent, Some(agent.message("s")));
            assert_eq!((shown(&agent).0, pending(&agent)), (WaitingYou, false));
            assert!(interrupted(&agent));
            assert_eq!((activities(&agent).0, agent.since_ms), (None, 5_000));
            assert!(!agent.busy());
            // Its next change alerts as usual.
            agent.feed("s", &hook("UserPromptSubmit", None, json!({})), now);
            agent.feed("s", &hook("Stop", None, json!({})), now);
            assert!(pending(&agent) && !interrupted(&agent));
        }
        // Subagents working or asking are interrupted with it; one waiting on its background
        // task is not.
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), now);
        agent.feed("s", &hook("PermissionRequest", Some("b"), json!({})), now);
        agent.feed("s", &hook("SubagentStart", Some("c"), json!({})), now);
        agent.feed("s", &launched("c", "taskId", "t1"), now);
        agent.feed("s", &stop_with("SubagentStop", Some("c"), &["t1"]), now);
        assert!(agent.busy());
        agent.interrupt("s", now);
        let subs = vec![
            ("a".into(), WaitingYou),
            ("b".into(), WaitingYou),
            ("c".into(), Working),
        ];
        assert_eq!(shown(&agent), (WaitingYou, subs));
        assert!(!pending(&agent));
        // Nothing to interrupt: nothing changes or is sent.
        for idle in ["SessionStart", "Stop", "StopFailure", "SessionEnd"] {
            let mut agent = Agent::new(1, now, 0);
            agent.feed("s", &hook(idle, None, json!({})), now);
            assert!(!agent.busy(), "{idle}");
            assert_eq!(agent.interrupt("s", now), None, "{idle}");
        }
    }

    #[test]
    fn session_start_makes_an_agent_idle_again() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &hook("Stop", None, json!({})), now);
        let idle = agent.feed("s", &hook("SessionStart", None, json!({})), now);
        assert_eq!(idle, Some(agent.message("s")));
        assert_eq!(shown(&agent).0, Idle);
    }

    #[test]
    fn events_without_a_state_change_nothing_and_send_nothing() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &hook("PreToolUse", None, json!({})), now);
        for event in [
            notification("auth_success"),
            hook("CwdChanged", None, json!({})),
            hook("SubagentStop", None, json!({})),
            hook("PostToolUse", None, json!({})),
        ] {
            assert_eq!(agent.feed("s", &event, now), None, "{:?}", event.kind);
            assert_eq!(shown(&agent).0, Working);
        }
    }

    #[test]
    fn a_change_returns_the_new_message() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 1_000);
        let later = now + Duration::from_millis(5);
        let sent = agent.feed("s", &hook("UserPromptSubmit", None, json!({})), later);
        assert_eq!(
            sent,
            Some(Control::AgentState {
                id: "s".into(),
                state: Working,
                urgency: 2,
                pending: false,
                interrupted: false,
                alert: None,
                notify: false,
                subagents: vec![],
                activity: None,
                asks: None,
                asks_since_ms: None,
                since_ms: 1_005,
                background: vec![],
                kept: false,
                remind_at: None,
                quiet: false,
                stop: None,
                failed: false,
                stuck: None,
            })
        );
    }

    /// The alert of a message `apply` sent, and whether its state may be writing files.
    fn alerts(sent: Option<Control>) -> Option<(Option<Alert>, bool)> {
        let Some(Control::AgentState { alert, state, .. }) = sent else {
            return None;
        };
        Some((alert, state.writes()))
    }

    #[test]
    fn a_new_state_alerts_when_the_agent_finished_or_waits_for_the_user() {
        use Alert::*;
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        let mut feed = |name: &str, extra| alerts(agent.feed("s", &hook(name, None, extra), now));
        let (none, ask) = (json!({}), json!({"tool_name": "AskUserQuestion"}));
        assert_eq!(feed("PreToolUse", none.clone()), Some((None, true)));
        // Working, then waiting for you: it finished.
        assert_eq!(feed("Stop", none.clone()), Some((Some(Finished), false)));
        // Staying there sends nothing, so nothing alerts again.
        assert_eq!(feed("Stop", none.clone()), None);
        // Entering a state that asks for an action alerts as one (17.16).
        let entered = Some((Some(Action), true));
        assert_eq!(feed("PermissionRequest", none.clone()), entered);
        assert_eq!(feed("PreToolUse", ask), entered);
        assert_eq!(
            feed("StopFailure", none.clone()),
            Some((Some(Action), false))
        );
        assert_eq!(feed("SessionStart", none.clone()), Some((None, false)));
        // From idle it did not finish anything.
        let idle = json!({"notification_type": "idle_prompt"});
        assert_eq!(feed("Notification", idle), Some((Some(Waiting), false)));
        assert_eq!(feed("SessionEnd", none), Some((None, false)));
        // The snapshot after `Welcome` never alerts.
        assert_eq!(alerts(Some(agent.message("s"))), Some((None, false)));

        // With subagents, then waiting for you: it finished too, when the only one left just
        // waits on its own background task (13.3).
        let mut agent = Agent::new(1, now, 0);
        let start = hook("SubagentStart", Some("a"), json!({}));
        assert_eq!(alerts(agent.feed("s", &start, now)), Some((None, true)));
        agent.feed("s", &launched("a", "backgroundTaskId", "b1"), now);
        agent.feed("s", &stop_with("SubagentStop", Some("a"), &["b1"]), now);
        let sent = alerts(agent.feed("s", &stop_with("Stop", None, &["b1"]), now));
        assert_eq!(sent, Some((Some(Finished), false)));
        assert_eq!(shown(&agent), (WaitingYou, vec![("a".into(), Working)]));

        // An interrupt: the user did it, so nothing alerts.
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &hook("PermissionRequest", None, json!({})), now);
        assert_eq!(alerts(agent.interrupt("s", now)), Some((None, false)));
    }

    #[test]
    fn a_turn_that_ends_with_subagents_still_at_work_has_not_finished() {
        use Alert::*;
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        let mut feed = |event: AgentEvent| {
            let sent = alerts(agent.feed("s", &event, now));
            (sent.map(|(alert, _)| alert), pending(&agent))
        };
        let wake = || hook("PreToolUse", None, json!({"tool_name": "Read"}));
        let quiet = (Some(None), false);
        // Two background subagents, and the agent ends its turn while both work.
        feed(hook("UserPromptSubmit", None, json!({})));
        feed(hook("SubagentStart", Some("a"), json!({})));
        feed(hook("SubagentStart", Some("b"), json!({})));
        assert_eq!(feed(stop_with("Stop", None, &["a", "b"])), quiet);
        // The first one ends and wakes it; its turn ends with the other still at work.
        assert_eq!(feed(stop_with("SubagentStop", Some("a"), &["b"])), quiet);
        assert_eq!(feed(wake()), quiet);
        assert_eq!(feed(stop_with("Stop", None, &["b"])), quiet);
        // A question of the one at work still alerts; its answer does not.
        let asks = hook("PermissionRequest", Some("b"), json!({"tool_name": "Bash"}));
        assert_eq!(feed(asks), (Some(Some(Action)), true));
        assert_eq!(feed(hook("PostToolUse", Some("b"), json!({}))), quiet);
        // The last one ends: the turn it wakes finishes.
        assert_eq!(feed(stop_with("SubagentStop", Some("b"), &[])), quiet);
        assert_eq!(feed(wake()), (Some(None), false));
        let done = (Some(Some(Finished)), true);
        assert_eq!(feed(stop_with("Stop", None, &[])), done);

        // A background shell task does not hold it back.
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &tool("PreToolUse", None, "Run server"), now);
        let sent = alerts(agent.feed("s", &stop_with("Stop", None, &["b1"]), now));
        assert_eq!(
            (sent, pending(&agent)),
            (Some((Some(Finished), false)), true)
        );
    }

    #[test]
    fn subagent_worktrees_leave_out_those_an_agent_or_a_terminal_is_in() {
        let now = Instant::now();
        let with = |placed: &str, subagents: &[(&str, &str)]| {
            let mut agent = Agent::new(1, now, 0);
            agent.worktree = Some(placed.into());
            for (id, cwd) in subagents {
                let start = hook("SubagentStart", Some(id), json!({"cwd": cwd}));
                agent.apply("s", &start, 0, now, &|cwd| Some(cwd.to_owned()));
            }
            agent
        };
        let none: [String; 0] = [];
        assert_eq!(
            subagent_worktrees([].iter(), none.iter()),
            Vec::<String>::new()
        );
        let agents = [
            with(
                "/r",
                &[("a", "/r/b"), ("b", "/r/a"), ("c", "/r/c"), ("d", "/r")],
            ),
            with("/r/c", &[("e", "/r/b")]),
        ];
        assert_eq!(
            subagent_worktrees(agents.iter(), none.iter()),
            ["/r/a", "/r/b"]
        );
        // Nor those where a terminal of the human's is (9.35).
        let terminals = ["/r/a".to_owned(), "/r/x".to_owned()];
        assert_eq!(
            subagent_worktrees(agents.iter(), terminals.iter()),
            ["/r/b"]
        );
    }

    #[test]
    fn an_agent_works_where_it_or_a_subagent_is_only_while_in_a_turn() {
        let now = Instant::now();
        let mut agent = Agent::working(1, now);
        assert!(!agent.works_in("/r"));
        agent.worktree = Some("/r".into());
        let start = hook("SubagentStart", Some("a"), json!({"cwd": "/r/a"}));
        agent.apply("s", &start, 0, now, &|cwd| Some(cwd.to_owned()));
        let works = |agent: &Agent| ["/r", "/r/a", "/x"].map(|w| agent.works_in(w));
        assert_eq!(works(&agent), [true, true, false]);
        agent.feed("s", &hook("SubagentStop", Some("a"), json!({})), now);
        agent.feed("s", &hook("Stop", None, json!({})), now);
        assert_eq!(works(&agent), [false, false, false]);
    }

    fn tool(name: &str, agent: Option<&str>, description: &str) -> AgentEvent {
        let input = json!({"tool_name": "Bash", "tool_input": {"description": description}});
        hook(name, agent, input)
    }

    fn activities(agent: &Agent) -> (Option<&str>, Vec<Option<&str>>) {
        let subs = agent.subagents.iter().map(|s| s.activity.as_deref());
        (agent.activity.as_deref(), subs.collect())
    }

    #[test]
    fn the_agent_keeps_its_last_activity_until_its_turn_ends() {
        let now = Instant::now();
        for end in ["Stop", "StopFailure", "SessionEnd"] {
            let mut agent = Agent::new(1, now, 0);
            let sent = agent.feed("s", &tool("PreToolUse", None, "Run tests"), now);
            let doing = Some("Run tests".to_owned());
            assert!(
                matches!(sent, Some(Control::AgentState { activity, .. }) if activity == doing)
            );
            // A tool that finishes, or an event without one, keeps it; a new one replaces it.
            agent.feed("s", &tool("PostToolUse", None, "x"), now);
            agent.feed("s", &notification("idle_prompt"), now);
            assert_eq!(activities(&agent), (Some("Run tests"), vec![]));
            let asking = agent.feed("s", &tool("PermissionRequest", None, "Deploy"), now);
            assert!(asking.is_some());
            assert_eq!(activities(&agent), (Some("Deploy"), vec![]));
            agent.feed("s", &hook(end, None, json!({})), now);
            assert_eq!(activities(&agent), (None, vec![]), "{end}");
        }
    }

    #[test]
    fn a_subagent_keeps_its_own_activity_until_it_stops() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &tool("PreToolUse", None, "Main"), now);
        agent.feed("s", &tool("PreToolUse", Some("a"), "First"), now);
        agent.feed("s", &hook("SubagentStart", Some("b"), json!({})), now);
        agent.feed("s", &tool("PreToolUse", Some("b"), "Second"), now);
        agent.feed("s", &tool("PermissionRequest", Some("a"), "Third"), now);
        let all = (Some("Main"), vec![Some("Third"), Some("Second")]);
        assert_eq!(activities(&agent), all);
        agent.feed("s", &hook("Stop", Some("b"), json!({})), now);
        assert_eq!(
            activities(&agent),
            (Some("Main"), vec![Some("Third"), None])
        );
        // Kept listed while its background task runs, its own turn is over.
        agent.feed("s", &launched("a", "taskId", "t1"), now);
        agent.feed("s", &stop_with("SubagentStop", Some("a"), &["t1"]), now);
        assert_eq!(activities(&agent), (Some("Main"), vec![None, None]));
    }

    #[test]
    fn silence_clears_the_activity_of_what_it_interrupts() {
        let start = Instant::now();
        let mut agent = Agent::new(1, start, 0);
        agent.feed("s", &tool("PreToolUse", None, "Main"), start);
        agent.feed("s", &tool("PreToolUse", Some("a"), "Sub"), start);
        agent.feed("s", &tool("PreToolUse", Some("b"), "Busy"), start);
        agent.feed("s", &launched("b", "taskId", "t1"), start);
        agent.feed("s", &stop_with("SubagentStop", Some("b"), &["t1"]), start);
        agent.feed("s", &hook("SubagentStart", Some("c"), json!({})), start);
        agent.feed("s", &tool("PreToolUse", Some("c"), "Done"), start);
        agent.feed("s", &hook("SessionStart", Some("c"), json!({})), start);
        assert_eq!(
            activities(&agent),
            (Some("Main"), vec![Some("Sub"), None, Some("Done")])
        );
        assert!(
            agent
                .reconcile("s", SILENCE, start, start + SILENCE)
                .is_some()
        );
        // An idle subagent is not interrupted, so it keeps what it last did.
        assert_eq!(activities(&agent), (None, vec![None, None, Some("Done")]));
    }

    fn since(agent: &Agent) -> (u64, Vec<u64>) {
        let subs = agent.subagents.iter().map(|s| s.since_ms);
        (agent.since_ms, subs.collect())
    }

    #[test]
    fn each_state_begins_on_the_wall_clock_when_it_changes() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut agent = Agent::new(1, start, 50_000);
        assert_eq!(since(&agent), (50_000, vec![]));
        agent.feed("s", &hook("UserPromptSubmit", None, json!({})), at(10));
        // Still working: the state goes on.
        agent.feed("s", &hook("PreToolUse", None, json!({})), at(20));
        assert_eq!(since(&agent), (50_010, vec![]));
        agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), at(30));
        agent.feed("s", &hook("PreToolUse", Some("a"), json!({})), at(40));
        agent.feed("s", &hook("SubagentStart", Some("b"), json!({})), at(50));
        assert_eq!(since(&agent), (50_030, vec![50_030, 50_050]));
        agent.feed(
            "s",
            &hook("PermissionRequest", Some("b"), json!({})),
            at(60),
        );
        assert_eq!(since(&agent), (50_060, vec![50_030, 50_060]));
        // A clock going back never makes a time before the agent began.
        agent.feed(
            "s",
            &hook("PostToolUse", Some("b"), json!({})),
            start - Duration::from_millis(1),
        );
        assert_eq!(since(&agent), (50_000, vec![50_030, 50_000]));
        assert!(
            agent
                .reconcile("s", SILENCE, at(60), at(60) + SILENCE)
                .is_some()
        );
        assert_eq!(since(&agent), (55_060, vec![55_060, 55_060]));
        // The Mac slept an hour, which the monotonic clock did not count: the clocks agree
        // again before the next change.
        let woken = at(70);
        agent.clock(woken, 3_655_070);
        agent.feed("s", &hook("PermissionRequest", None, json!({})), at(80));
        assert_eq!(since(&agent), (3_655_080, vec![55_060, 55_060]));
    }

    #[test]
    fn subagents_are_listed_until_they_stop() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &hook("PreToolUse", None, json!({})), now);
        let sent = agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), now);
        assert_eq!(
            sent,
            Some(Control::AgentState {
                id: "s".into(),
                state: WithSubagents,
                urgency: 3,
                pending: false,
                interrupted: false,
                alert: None,
                notify: false,
                subagents: vec![SubagentState {
                    id: "a".into(),
                    agent_type: Some("Explore".into()),
                    teammate_name: None,
                    state: Working,
                    worktree: None,
                    activity: None,
                    since_ms: 0,
                    model: None,
                    effort: None,
                    stuck: None,
                }],
                activity: None,
                asks: None,
                asks_since_ms: None,
                since_ms: 0,
                background: vec![],
                kept: false,
                remind_at: None,
                quiet: false,
                stop: None,
                failed: false,
                stuck: None,
            })
        );
        agent.feed("s", &hook("SubagentStart", Some("b"), json!({})), now);
        agent.feed("s", &hook("Stop", Some("b"), json!({})), now);
        let both = vec![("a".into(), Working), ("b".into(), WaitingYou)];
        assert_eq!(shown(&agent), (WaitingYou, both));
        agent.feed("s", &hook("SubagentStop", Some("b"), json!({})), now);
        assert_eq!(shown(&agent), (WithSubagents, vec![("a".into(), Working)]));
        agent.feed("s", &hook("SessionEnd", Some("a"), json!({})), now);
        assert_eq!(shown(&agent), (Working, vec![]));
    }

    /// What each subagent runs with, by its own hooks.
    fn runs_with(agent: &Agent) -> Vec<(Option<&str>, Option<Effort>)> {
        let subs = agent.subagents.iter();
        subs.map(|s| (s.model.as_deref(), s.effort)).collect()
    }

    #[test]
    fn a_subagents_model_and_effort_are_its_own() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        let with = |model: &str, effort: &str| {
            json!({"model": model, "effort": {"level": effort},
                   "context_window": {"context_window_size": 200_000}})
        };
        agent.feed("s", &hook("PreToolUse", None, with("main", "max")), now);
        // An older Claude Code, or a start: nothing known.
        agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), now);
        assert_eq!(runs_with(&agent), [(None, None)]);
        // Said by a call that changes nothing else, so it is sent.
        let call = hook("PreToolUse", Some("a"), with("claude-haiku-4-5", "low"));
        assert!(agent.feed("s", &call, now).is_some());
        assert!(agent.feed("s", &call, now).is_none());
        let haiku = (Some("claude-haiku-4-5"), Some(Effort::Low));
        assert_eq!(runs_with(&agent), [haiku]);
        // One first seen by such a call; its agent's own changes neither.
        let other = hook("PreToolUse", Some("b"), with("claude-sonnet-5", "high"));
        agent.feed("s", &other, now);
        agent.feed("s", &hook("PostToolUse", None, with("main", "xhigh")), now);
        let sonnet = (Some("claude-sonnet-5"), Some(Effort::High));
        assert_eq!(runs_with(&agent), [haiku, sonnet]);
        // Without a model the last one stays; a tool call without effort has none.
        agent.feed("s", &hook("PermissionRequest", Some("a"), json!({})), now);
        assert_eq!(runs_with(&agent), [haiku, sonnet]);
        agent.feed("s", &hook("PostToolUse", Some("a"), json!({})), now);
        assert_eq!(runs_with(&agent), [(haiku.0, None), sonnet]);
    }

    #[test]
    fn a_late_event_does_not_change_the_model_or_the_effort() {
        let now = Instant::now();
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("s.jsonl");
        let usage = json!({"input_tokens": 7, "output_tokens": 2});
        let turn = json!({"type": "assistant", "message": {"model": "old", "usage": usage}});
        std::fs::write(&log, format!("{turn}\n")).unwrap();
        let mut agent = Agent::new(1, now, 0);
        let with = |model: &str| json!({"model": model, "effort": {"level": "high"}});
        for (sub, sent_ns, model) in [
            (None, 5, "new"),
            (None, 4, "late"),
            (Some("a"), 5, "sub"),
            (Some("a"), 4, "late"),
        ] {
            let event = hook("PreToolUse", sub, with(model));
            agent.apply("s", &event, sent_ns, now, &|_| None);
        }
        // A teammate's idle without its id is not the agent's.
        let idle = hook("TeammateIdle", None, with("mate"));
        agent.apply("s", &idle, 6, now, &|_| None);
        assert_eq!(runs_with(&agent), [(Some("sub"), Some(Effort::High))]);
        let sent = agent.usage.read("s", &[dir.path().to_owned()], &log);
        let expected = Control::AgentUsage {
            id: "s".into(),
            context_tokens: 7,
            context_limit: 200_000,
            output_tokens: 2,
            model: Some("new".into()),
            effort: Some(Effort::High),
        };
        assert_eq!(sent, Some(expected));
    }

    #[test]
    fn the_most_urgent_state_wins() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), now);
        agent.feed("s", &hook("SubagentStart", Some("b"), json!({})), now);
        agent.feed("s", &hook("PermissionRequest", Some("b"), json!({})), now);
        assert_eq!(shown(&agent).0, WaitingPermission);
        agent.feed("s", &hook("StopFailure", None, json!({})), now);
        assert_eq!(shown(&agent).0, WaitingPermission);
        agent.feed("s", &hook("PostToolUse", Some("b"), json!({})), now);
        assert_eq!(shown(&agent).0, Error);
        agent.feed("s", &hook("Stop", None, json!({})), now);
        assert_eq!(shown(&agent).0, WaitingYou);
        agent.feed("s", &hook("SessionStart", None, json!({})), now);
        assert_eq!(shown(&agent).0, WithSubagents);
    }

    #[test]
    fn subagent_events_without_a_state_keep_it() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &hook("PermissionRequest", Some("a"), json!({})), now);
        let other = hook("Notification", Some("a"), json!({"notification_type": "x"}));
        assert_eq!(agent.feed("s", &other, now), None);
        // An unknown subagent without a state is not added.
        let unknown = hook("Notification", Some("z"), json!({"notification_type": "x"}));
        assert_eq!(agent.feed("s", &unknown, now), None);
        assert_eq!(
            shown(&agent),
            (WaitingPermission, vec![("a".into(), WaitingPermission)])
        );
    }

    #[test]
    fn subagents_are_limited_in_number_and_id_length() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        let long = "x".repeat(MAX_ID + 1);
        let at_limit = "y".repeat(MAX_ID);
        let start =
            |id: &str, kind: &str| hook("SubagentStart", Some(id), json!({"agent_type": kind}));
        assert_eq!(agent.feed("s", &start(&long, "t"), now), None);
        assert_eq!(agent.feed("s", &start("a", &long), now), None);
        assert!(agent.feed("s", &start(&at_limit, &at_limit), now).is_some());
        for n in 1..MAX_SUBAGENTS {
            assert!(agent.feed("s", &start(&n.to_string(), "t"), now).is_some());
        }
        assert_eq!(agent.feed("s", &start("last", "t"), now), None);
        assert_eq!(shown(&agent).1.len(), MAX_SUBAGENTS);
        // A subagent without a type is kept.
        agent.feed("s", &hook("SubagentStop", Some("1"), json!({})), now);
        let untyped = ClaudeCode.translate(
            "SubagentStart",
            None,
            json!({"session_id": "s", "agent_id": "u"}),
        );
        assert!(agent.feed("s", &untyped, now).is_some());
    }

    #[test]
    fn silence_turns_working_into_waiting_you() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut agent = Agent::new(1, start, 0);
        agent.feed("s", &hook("PreToolUse", None, json!({})), at(1_000));
        agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), at(1_000));
        agent.feed(
            "s",
            &hook("PermissionRequest", Some("b"), json!({})),
            at(1_000),
        );
        agent.feed("s", &hook("Stop", Some("c"), json!({})), at(1_000));
        // Counted from the later of the last output and the last hook event, for as long as
        // the setting says.
        let longer = Duration::from_secs(10);
        assert_eq!(agent.reconcile("s", longer, at(2_000), at(7_000)), None);
        assert_eq!(agent.reconcile("s", SILENCE, at(2_000), at(6_999)), None);
        assert_eq!(agent.reconcile("s", SILENCE, start, at(5_999)), None);
        let sent = agent.reconcile("s", SILENCE, at(2_000), at(7_000));
        assert_eq!(sent, Some(agent.message("s")));
        // A dialog stays: it is static on screen.
        let subs = vec![
            ("a".to_owned(), WaitingYou),
            ("b".to_owned(), WaitingPermission),
            ("c".to_owned(), WaitingYou),
        ];
        assert_eq!(shown(&agent), (WaitingPermission, subs));
        // Nothing left to change; output alone does not move it back.
        assert_eq!(agent.reconcile("s", SILENCE, at(7_000), at(20_000)), None);
        assert_eq!(shown(&agent).0, WaitingPermission);
        assert_eq!(activities(&agent).0, None);
    }

    #[test]
    fn silence_leaves_other_states_alone() {
        let start = Instant::now();
        let late = start + SILENCE * 2;
        let tool = |name: &str| json!({"tool_name": name});
        for (name, extra, state) in [
            ("SessionStart", json!({}), Idle),
            ("StopFailure", json!({}), Error),
            ("SessionEnd", json!({}), Ended),
            ("PermissionRequest", tool("Bash"), WaitingPermission),
            ("PreToolUse", tool("AskUserQuestion"), WaitingAnswer),
            ("PreToolUse", tool("ExitPlanMode"), WaitingPlan),
            (
                "Elicitation",
                json!({"mcp_server_name": "db"}),
                WaitingAnswer,
            ),
        ] {
            let mut agent = Agent::new(1, start, 0);
            agent.feed("s", &hook(name, None, extra), start);
            assert_eq!(agent.reconcile("s", SILENCE, start, late), None, "{name}");
            assert_eq!(shown(&agent).0, state);
        }
        // Output newer than `now` (clock races) counts as no silence.
        let mut agent = Agent::new(1, start, 0);
        agent.feed("s", &hook("PreToolUse", None, json!({})), start);
        assert_eq!(agent.reconcile("s", SILENCE, late, start), None);
    }

    /// The sessions with the agent's terminal in view: session 1 when `watched`, else none.
    /// The apps with the agent's terminal in view: app "1" when `watched`, else none.
    fn by(watched: bool) -> HashSet<String> {
        (watched.then(|| "1".to_owned())).into_iter().collect()
    }

    /// The apps `keys`.
    fn apps(keys: &[&str]) -> HashSet<String> {
        keys.iter().map(|k| (*k).to_owned()).collect()
    }

    #[test]
    fn each_app_sees_an_agent_waiting_for_it_in_its_own_view() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.viewed_by(apps(&["1"]));
        agent.feed("s", &hook("PreToolUse", None, json!({})), now);
        // It finishes in app 1's view: seen there, not by app 2.
        agent.feed("s", &hook("Stop", None, json!({})), now);
        assert!(agent.watched && agent.seen_by("1") && !agent.seen_by("2"));
        // App 2 looks too: seen by it now, its message unchanged but sent for it.
        assert!(agent.watch("s", apps(&["2"])).is_some());
        assert!(agent.seen_by("2") && agent.seen_by("1"));
        assert!(agent.watchers == apps(&["2"]));
        assert!(agent.seen_where(&|k| k == "1") && !agent.seen_where(&|k| k == "3"));
        // Looking again sees nothing new.
        assert_eq!(agent.watch("s", apps(&["2"])), None);
        // Its person left the Sharing list: forgotten.
        agent.forget_seen(&|k| k != "2");
        assert!(agent.seen_by("1") && !agent.seen_by("2"));
        // Its next change is pending for both again; an interrupt is seen by everyone.
        agent.feed("s", &hook("PreToolUse", None, json!({})), now);
        assert!(!agent.seen_by("1") && !agent.seen_by("2"));
        agent.viewed_by(HashSet::new());
        assert!(!agent.watched);
        agent.interrupt("s", now);
        assert!(agent.seen_by("1") && agent.seen_by("3"));
        // A dialog in view is seen by no one.
        agent.feed("s", &hook("PermissionRequest", None, json!({})), now);
        assert_eq!(agent.watch("s", apps(&["1"])), None);
        assert!(!agent.seen_by("1"));
    }

    #[test]
    fn an_agent_remembers_the_last_apps_that_saw_it_only() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &hook("PreToolUse", None, json!({})), now);
        agent.feed("s", &hook("Stop", None, json!({})), now);
        for i in 0..=SEEN_MOST {
            agent.watch("s", apps(&[&i.to_string()]));
        }
        // The first is forgotten, the last ones kept.
        assert!(!agent.seen_by("0"));
        assert!(agent.seen_by("1") && agent.seen_by(&SEEN_MOST.to_string()));
        // One person's apps: their oldest goes past their share, nobody else's.
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &hook("PreToolUse", None, json!({})), now);
        agent.feed("s", &hook("Stop", None, json!({})), now);
        agent.watch("s", apps(&["carol\nc1"]));
        for i in 0..=SEEN_PER_PERSON {
            agent.watch("s", apps(&[&format!("bob\nb{i}")]));
        }
        assert!(!agent.seen_by("bob\nb0") && agent.seen_by("bob\nb1"));
        assert!(agent.seen_by(&format!("bob\nb{SEEN_PER_PERSON}")));
        assert!(agent.seen_by("carol\nc1"));
    }

    fn interrupted(agent: &Agent) -> bool {
        matches!(
            agent.message("s"),
            Control::AgentState {
                interrupted: true,
                ..
            }
        )
    }

    fn pending(agent: &Agent) -> bool {
        matches!(
            agent.message("s"),
            Control::AgentState { pending: true, .. }
        )
    }

    /// `hive agents` lists what the app is told of the agent.
    #[test]
    fn a_listed_agent_is_what_its_messages_say() {
        let now = Instant::now();
        let mut agent = Agent::new(4, now, 0);
        agent.project = Some("/r".into());
        agent.worktree = Some("/r/w".into());
        agent.cwd = Some("/r/w/x".into());
        agent.title = Some("fix".into());
        agent.feed("s", &tool("PreToolUse", None, "Run tests"), now);
        agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), now);
        let listed = agent.listed("s");
        let expected = ListedAgent {
            id: "s".into(),
            terminal: 4,
            project: Some("/r".into()),
            worktree: Some("/r/w".into()),
            cwd: Some("/r/w/x".into()),
            title: Some("fix".into()),
            state: listed.state,
            pending: listed.pending,
            since_ms: listed.since_ms,
            activity: listed.activity.clone(),
            subagents: listed.subagents.clone(),
            usage: None,
        };
        // The state, pending, since, activity and subagents are the `agent_state`'s.
        assert_eq!(
            agent.message("s"),
            Control::AgentState {
                id: "s".into(),
                state: listed.state,
                urgency: listed.state.urgency(),
                pending: listed.pending,
                interrupted: false,
                alert: None,
                notify: false,
                subagents: listed.subagents.clone(),
                activity: listed.activity.clone(),
                asks: None,
                asks_since_ms: None,
                since_ms: listed.since_ms,
                background: vec![],
                kept: false,
                remind_at: None,
                quiet: false,
                stop: None,
                failed: false,
                stuck: None,
            }
        );
        assert_eq!(listed, expected);
        assert_eq!(listed.state, WithSubagents);
        assert_eq!(listed.subagents.len(), 1);
        // Pending like its `agent_state`: not once seen.
        agent.feed("s", &hook("SubagentStop", Some("a"), json!({})), now);
        agent.feed("s", &hook("Stop", None, json!({})), now);
        assert_eq!(agent.listed("s").state, WaitingYou);
        assert!(agent.listed("s").pending);
        assert!(agent.watch("s", by(true)).is_some());
        assert!(!agent.listed("s").pending);
    }

    #[test]
    fn finishing_while_watched_is_seen_until_the_state_changes() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.watched = true;
        agent.feed("s", &hook("PreToolUse", None, json!({})), now);
        let sent = agent.feed("s", &hook("Stop", None, json!({})), now);
        // Seen (not pending, below), yet it still finished: a tone and an inbox item.
        assert_eq!(alerts(sent), Some((Some(Alert::Finished), false)));
        assert_eq!((shown(&agent).0, pending(&agent)), (WaitingYou, false));
        // Looking away later keeps it seen, and so do events that change nothing shown.
        agent.watched = false;
        agent.feed("s", &hook("Stop", None, json!({})), now);
        assert!(!pending(&agent));
        // Its next change makes it pending again as usual.
        agent.feed("s", &hook("StopFailure", None, json!({})), now);
        assert_eq!((shown(&agent).0, pending(&agent)), (Error, true));
        agent.feed("s", &hook("PreToolUse", None, json!({})), now);
        agent.feed("s", &hook("Stop", None, json!({})), now);
        assert_eq!((shown(&agent).0, pending(&agent)), (WaitingYou, true));
    }

    #[test]
    fn looking_at_an_agent_waiting_for_you_makes_it_seen_until_its_state_changes() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        // Not waiting for you: coming into view changes nothing.
        assert_eq!(agent.watch("s", by(true)), None);
        assert_eq!(agent.watch("s", by(false)), None);
        // It finishes out of view: pending.
        agent.feed("s", &hook("PreToolUse", None, json!({})), now);
        agent.feed("s", &hook("Stop", None, json!({})), now);
        assert!(pending(&agent));
        assert_eq!(agent.watch("s", by(false)), None);
        // In view later: seen at once, its message says so; looking again sends nothing.
        let sent = agent.watch("s", by(true));
        assert!(agent.watched);
        assert_eq!(sent, Some(agent.message("s")));
        assert!(!pending(&agent));
        assert_eq!(agent.watch("s", by(true)), None);
        // Out of view again: still seen.
        assert_eq!(agent.watch("s", by(false)), None);
        assert!(!agent.watched && !pending(&agent));
        // Its next finish, out of view, is pending again.
        agent.feed("s", &hook("PreToolUse", None, json!({})), now);
        agent.feed("s", &hook("Stop", None, json!({})), now);
        assert!(pending(&agent));
        // A dialog or an error in view stays pending.
        for (name, state) in [
            ("PermissionRequest", WaitingPermission),
            ("StopFailure", Error),
        ] {
            agent.feed("s", &hook(name, None, json!({})), now);
            assert_eq!(agent.watch("s", by(true)), None, "{name}");
            assert_eq!((shown(&agent).0, pending(&agent)), (state, true), "{name}");
            agent.watch("s", by(false));
        }
    }

    /// The alert and `notify` of a message `apply` sent.
    fn notifies(sent: Option<Control>) -> Option<(Option<Alert>, bool)> {
        let Some(Control::AgentState { alert, notify, .. }) = sent else {
            return None;
        };
        Some((alert, notify))
    }

    #[test]
    fn every_alert_notifies_unless_the_agent_is_watched() {
        use Alert::*;
        let now = Instant::now();
        let none = json!({});
        let tool = |name: &str| json!({ "tool_name": name });
        let idle = json!({"notification_type": "idle_prompt"});
        let changes = [
            ("PreToolUse", none.clone(), Working, None),
            ("Stop", none.clone(), WaitingYou, Some(Finished)),
            (
                "PermissionRequest",
                none.clone(),
                WaitingPermission,
                Some(Action),
            ),
            (
                "PreToolUse",
                tool("ExitPlanMode"),
                WaitingPlan,
                Some(Action),
            ),
            (
                "PreToolUse",
                tool("AskUserQuestion"),
                WaitingAnswer,
                Some(Action),
            ),
            ("StopFailure", none.clone(), Error, Some(Action)),
            ("SessionStart", none, Idle, None),
            ("Notification", idle, WaitingYou, Some(Waiting)),
        ];
        // Watched: its terminal is in view and the window has the focus (the daemon's `view`).
        for watched in [false, true] {
            let mut agent = Agent::new(1, now, 0);
            agent.watched = watched;
            for (name, extra, state, alert) in changes.clone() {
                let sent = notifies(agent.feed("s", &hook(name, None, extra), now));
                let notify = alert.is_some() && !watched;
                assert_eq!(shown(&agent).0, state, "{name}");
                assert_eq!(sent, Some((alert, notify)), "{name}, watched: {watched}");
            }
            // Staying there sends nothing, so nothing notifies again.
            let again = notification("idle_prompt");
            assert_eq!(notifies(agent.feed("s", &again, now)), None);
            // The snapshot after `Welcome` never notifies.
            assert_eq!(notifies(Some(agent.message("s"))), Some((None, false)));
        }
        // An interrupt alerts nothing, so it notifies nothing.
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &hook("PermissionRequest", None, json!({})), now);
        assert_eq!(notifies(agent.interrupt("s", now)), Some((None, false)));
        // Nor does a turn that ends while a subagent is still at work (13.3), out of view too;
        // the turn that ends with none left finishes and notifies.
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &hook("UserPromptSubmit", None, json!({})), now);
        agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), now);
        let quiet = notifies(agent.feed("s", &stop_with("Stop", None, &["a"]), now));
        assert_eq!(quiet, Some((None, false)));
        agent.feed("s", &stop_with("SubagentStop", Some("a"), &[]), now);
        agent.feed("s", &hook("PreToolUse", None, json!({})), now);
        let done = notifies(agent.feed("s", &stop_with("Stop", None, &[]), now));
        assert_eq!(done, Some((Some(Finished), true)));
    }

    #[test]
    fn waiting_for_you_while_watched_is_seen() {
        let now = Instant::now();
        let watched = |events: &[AgentEvent]| {
            let mut agent = Agent::new(1, now, 0);
            agent.watched = true;
            for event in events {
                agent.feed("s", event, now);
            }
            (shown(&agent).0, pending(&agent))
        };
        let stop = hook("Stop", None, json!({}));
        let with = hook("SubagentStart", Some("a"), json!({}));
        let sub_stop = hook("Stop", Some("a"), json!({}));
        assert_eq!(watched(&[with, sub_stop]), (WaitingYou, false));
        // Waiting for you without finishing anything, in view, is seen too (15.6).
        assert_eq!(watched(&[notification("idle_prompt")]), (WaitingYou, false));
        let ask = hook("PermissionRequest", None, json!({}));
        let tool = hook("PreToolUse", None, json!({}));
        assert_eq!(watched(&[tool, ask.clone(), stop]), (WaitingYou, false));
        // A dialog or an error asks for an action: pending, in view or not.
        assert_eq!(watched(&[ask]), (WaitingPermission, true));
        let failed = hook("StopFailure", None, json!({}));
        assert_eq!(watched(&[failed]), (Error, true));
        // Interrupted (silence) while watched is finishing too.
        let mut agent = Agent::new(1, now, 0);
        agent.watched = true;
        agent.feed("s", &hook("PreToolUse", None, json!({})), now);
        assert!(agent.reconcile("s", SILENCE, now, now + SILENCE).is_some());
        assert_eq!((shown(&agent).0, pending(&agent)), (WaitingYou, false));
    }

    fn worktrees(agent: &Agent) -> Vec<(&str, Option<&str>)> {
        let subs = agent.subagents.iter();
        subs.map(|s| (s.id.as_str(), s.worktree.as_deref()))
            .collect()
    }

    #[test]
    fn a_worktree_hook_naming_a_subagent_gives_it_that_worktree_until_removed() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        let create = |sub: &str, path: &str| {
            hook("WorktreeCreate", Some(sub), json!({"worktree_path": path}))
        };
        // Unknown subagents are not added by it.
        assert_eq!(agent.feed("s", &create("a", "/r/w"), now), None);
        agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), now);
        agent.feed("s", &hook("SubagentStart", Some("b"), json!({})), now);
        let sent = agent.feed("s", &create("a", "/r/w"), now);
        assert_eq!(sent, Some(agent.message("s")));
        assert_eq!(worktrees(&agent), [("a", Some("/r/w")), ("b", None)]);
        // Other events keep it; a path without its worktree or too long is ignored.
        agent.feed("s", &hook("PreToolUse", Some("a"), json!({})), now);
        let bare = hook("WorktreeCreate", Some("b"), json!({}));
        assert_eq!(agent.feed("s", &bare, now), None);
        let long = format!("/{}", "x".repeat(MAX_PATH));
        assert_eq!(agent.feed("s", &create("b", &long), now), None);
        let at_limit = &long[1..];
        assert!(agent.feed("s", &create("b", at_limit), now).is_some());
        assert_eq!(
            worktrees(&agent),
            [("a", Some("/r/w")), ("b", Some(at_limit))]
        );
        // Its removal, from the agent or a subagent, unlinks only that worktree.
        let remove = |path: &str| hook("WorktreeRemove", None, json!({"worktree_path": path}));
        assert_eq!(agent.feed("s", &remove("/r/other"), now), None);
        assert!(agent.feed("s", &remove("/r/w"), now).is_some());
        assert_eq!(worktrees(&agent), [("a", None), ("b", Some(at_limit))]);
        let by_sub = hook(
            "WorktreeRemove",
            Some("b"),
            json!({"worktree_path": at_limit}),
        );
        assert!(agent.feed("s", &by_sub, now).is_some());
        assert_eq!(worktrees(&agent), [("a", None), ("b", None)]);
    }

    #[test]
    fn a_subagent_working_in_another_worktree_owns_it() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        let at = |cwd: &str| hook("PreToolUse", Some("a"), json!({"cwd": cwd}));
        let asked = std::cell::Cell::new(0);
        let place = |cwd: &str| {
            asked.set(asked.get() + 1);
            let own = cwd.starts_with("/r/w");
            Some(if own { "/r/w" } else { "/r" }.to_owned())
        };
        // Without the agent's own worktree nothing is placed.
        assert!(agent.apply("s", &at("/r/w"), 0, now, &place).is_some());
        assert_eq!((asked.get(), worktrees(&agent)), (0, vec![("a", None)]));
        agent.worktree = Some("/r".into());
        // In the agent's worktree: not its own; the same cwd is not placed twice.
        assert_eq!(agent.apply("s", &at("/r/src"), 0, now, &place), None);
        assert_eq!(agent.apply("s", &at("/r/src"), 0, now, &place), None);
        assert_eq!((asked.get(), worktrees(&agent)), (1, vec![("a", None)]));
        let sent = agent.apply("s", &at("/r/w/src"), 0, now, &place);
        assert_eq!(sent, Some(agent.message("s")));
        assert_eq!(worktrees(&agent), [("a", Some("/r/w"))]);
        // Once linked, it keeps it wherever it goes.
        assert_eq!(agent.apply("s", &at("/r"), 0, now, &place), None);
        assert_eq!(asked.get(), 2);
        // Leaving forgets it all: back with the same cwd, it is placed again.
        agent.feed("s", &hook("SubagentStop", Some("a"), json!({})), now);
        agent.apply("s", &at("/r/w/src"), 0, now, &place);
        assert_eq!(
            (asked.get(), worktrees(&agent)),
            (3, vec![("a", Some("/r/w"))])
        );
        // A subagent without a cwd, or with one too long, is not placed.
        let b = |extra| hook("PreToolUse", Some("b"), extra);
        agent.apply("s", &b(json!({})), 0, now, &place);
        let long = format!("/r/w/{}", "x".repeat(MAX_PATH));
        agent.apply("s", &b(json!({"cwd": long})), 0, now, &place);
        assert_eq!(asked.get(), 3);
        let at_limit = &long[..MAX_PATH];
        agent.apply("s", &b(json!({"cwd": at_limit})), 0, now, &place);
        assert_eq!(asked.get(), 4);
        assert_eq!(
            worktrees(&agent),
            [("a", Some("/r/w")), ("b", Some("/r/w"))]
        );
    }

    #[test]
    fn an_event_older_than_the_last_one_applied_does_not_change_the_state() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        let at = |agent: &mut Agent, event: &AgentEvent, sent| {
            agent.apply("s", event, sent, now, &|_| None)
        };
        let edit = json!({"tool_name": "Edit", "tool_input": {"file_path": "/a"}});
        let (pre, ask) = (
            hook("PreToolUse", None, edit.clone()),
            hook("PermissionRequest", None, edit),
        );
        // Sent in this order, delivered in reverse: the later one's state and activity win.
        assert!(at(&mut agent, &ask, 20).is_some());
        assert_eq!(at(&mut agent, &pre, 10), None);
        assert_eq!(shown(&agent), (WaitingPermission, vec![]));
        assert_eq!(agent.activity.as_deref(), Some("Editing /a"));
        // The older one did not lower the bar; an event sent at the same time applies.
        assert_eq!(at(&mut agent, &pre, 15), None);
        at(&mut agent, &hook("PostToolUse", None, json!({})), 20);
        assert_eq!(shown(&agent), (Working, vec![]));

        // Each subagent has its own order: a's later event does not hold b's back, nor the
        // agent's.
        let sub = |name, id, extra| hook(name, Some(id), extra);
        at(&mut agent, &sub("PermissionRequest", "a", json!({})), 50);
        at(&mut agent, &sub("SubagentStart", "b", json!({})), 30);
        at(&mut agent, &hook("Stop", None, json!({})), 40);
        let subs = vec![("a".into(), WaitingPermission), ("b".into(), Working)];
        assert_eq!(shown(&agent), (WaitingPermission, subs.clone()));
        // A late event of a subagent changes neither its state nor its activity.
        let bash = json!({"tool_name": "Bash", "tool_input": {"command": "ls"}});
        assert_eq!(at(&mut agent, &sub("PreToolUse", "a", bash), 45), None);
        assert_eq!(shown(&agent).1, subs);
        assert_eq!(agent.subagents[0].activity, None);
        // Nor wakes one that stopped to wait on its background task, which it still records.
        at(&mut agent, &launched("b", "backgroundTaskId", "t1"), 31);
        at(
            &mut agent,
            &stop_with("SubagentStop", Some("b"), &["t1"]),
            35,
        );
        at(&mut agent, &launched("b", "backgroundTaskId", "t2"), 32);
        assert!(agent.waiting.contains("b"));
        at(&mut agent, &stop_with("Stop", None, &["t2"]), 60);
        assert_eq!(shown(&agent).1[1], ("b".into(), Working));
        // A subagent that left starts over.
        at(
            &mut agent,
            &stop_with("SubagentStop", Some("a"), &["t2"]),
            55,
        );
        assert!(!agent.stamps.contains_key(&Some("a".into())));
        at(&mut agent, &sub("PreToolUse", "a", json!({})), 1);
        let subs = vec![("b".into(), Working), ("a".into(), Working)];
        assert_eq!(shown(&agent).1, subs);
    }

    /// `PostToolUse` of a subagent's tool that started background task `task` under `key`.
    fn launched(sub: &str, key: &str, task: &str) -> AgentEvent {
        hook(
            "PostToolUse",
            Some(sub),
            json!({"tool_response": {key: task}}),
        )
    }

    /// A stop carrying Claude Code's list of the session's running background tasks.
    fn stop_with(name: &str, sub: Option<&str>, live: &[&str]) -> AgentEvent {
        let tasks: Vec<_> = live
            .iter()
            .map(|id| json!({"id": id, "status": "running"}))
            .collect();
        hook(name, sub, json!({"background_tasks": tasks}))
    }

    #[test]
    fn a_subagent_waiting_on_its_background_task_stays_listed_until_it_is_done() {
        let start = Instant::now();
        let mut agent = Agent::new(1, start, 0);
        agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), start);
        let bash = json!({"tool_name": "Bash", "tool_input": {"run_in_background": true}});
        agent.feed("s", &hook("PreToolUse", Some("a"), bash), start);
        agent.feed("s", &launched("a", "backgroundTaskId", "b1"), start);
        // Silence before it stops makes it waiting for you; stopping to wait makes it working.
        agent.reconcile("s", SILENCE, start, start + SILENCE);
        let late = start + SILENCE;
        let stop = stop_with("SubagentStop", Some("a"), &["a", "b1"]);
        assert!(agent.feed("s", &stop, late).is_some());
        assert_eq!(shown(&agent), (WithSubagents, vec![("a".into(), Working)]));
        // It stays working through silence, the agent's own events and tasks listed again.
        assert_eq!(
            agent.reconcile("s", SILENCE, late, late + SILENCE * 2),
            None
        );
        agent.feed("s", &hook("PreToolUse", None, json!({})), late);
        agent.feed("s", &stop_with("Stop", None, &["b1"]), late);
        assert_eq!(shown(&agent).1, [("a".into(), Working)]);
        // Woken by the notice it starts again, waits on a monitor, then stops with none left.
        agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), late);
        agent.feed("s", &launched("a", "taskId", "m1"), late);
        agent.feed("s", &stop_with("SubagentStop", Some("a"), &["m1"]), late);
        assert_eq!(shown(&agent).1, [("a".into(), Working)]);
        agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), late);
        agent.feed("s", &stop_with("SubagentStop", Some("a"), &["b1"]), late);
        assert_eq!(shown(&agent), (WaitingYou, vec![]));
        // Another subagent's running tasks do not keep one; neither does a stop without a list.
        agent.feed("s", &hook("SubagentStart", Some("b"), json!({})), late);
        agent.feed("s", &launched("b", "agentId", "x"), late);
        agent.feed(
            "s",
            &stop_with("SubagentStop", Some("b"), &["b1", "m1"]),
            late,
        );
        agent.feed("s", &hook("SubagentStart", Some("c"), json!({})), late);
        agent.feed("s", &launched("c", "backgroundTaskId", "b2"), late);
        agent.feed("s", &hook("SubagentStop", Some("c"), json!({})), late);
        assert_eq!(shown(&agent), (WaitingYou, vec![]));
    }

    #[test]
    fn a_waiting_subagent_leaves_when_its_tasks_end_its_worktree_goes_or_it_ends() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        for sub in ["a", "b", "c", "d"] {
            agent.feed("s", &hook("SubagentStart", Some(sub), json!({})), now);
            let task = format!("t{sub}");
            agent.feed("s", &launched(sub, "backgroundTaskId", &task), now);
        }
        let create = |sub| {
            hook(
                "WorktreeCreate",
                Some(sub),
                json!({"worktree_path": "/r/w"}),
            )
        };
        agent.feed("s", &create("b"), now);
        agent.feed("s", &create("c"), now);
        let all = ["ta", "tb", "tc", "td"];
        for sub in ["a", "b", "d"] {
            agent.feed("s", &stop_with("SubagentStop", Some(sub), &all), now);
        }
        assert_eq!(shown(&agent).1.len(), 4);
        // Its worktree removed: the waiting one leaves, the working one only loses it.
        let remove = hook("WorktreeRemove", None, json!({"worktree_path": "/r/w"}));
        agent.feed("s", &remove, now);
        assert_eq!(worktrees(&agent), [("a", None), ("c", None), ("d", None)]);
        // A later list without its tasks (here from the agent's `Stop`).
        agent.feed("s", &stop_with("Stop", None, &["tc", "td"]), now);
        assert_eq!(worktrees(&agent), [("c", None), ("d", None)]);
        agent.feed("s", &hook("SessionEnd", Some("d"), json!({})), now);
        assert_eq!(worktrees(&agent), [("c", None)]);
    }

    /// A teammate's `TeammateIdle`, with its name.
    fn idle(sub: &str, name: &str) -> AgentEvent {
        hook("TeammateIdle", Some(sub), json!({"teammate_name": name}))
    }

    /// Every order the docs allow for a teammate's end of turn.
    fn turn_ends(sub: &str, name: &str) -> [Vec<AgentEvent>; 3] {
        let stop = || hook("SubagentStop", Some(sub), json!({}));
        [
            vec![stop(), idle(sub, name)],
            vec![idle(sub, name), stop()],
            vec![idle(sub, name)],
        ]
    }

    #[test]
    fn a_teammate_ends_its_turn_the_same_in_every_order() {
        let now = Instant::now();
        let team = |ends: &[AgentEvent], first: bool| {
            let mut agent = Agent::new(1, now, 0);
            agent.feed("s", &hook("UserPromptSubmit", None, json!({})), now);
            agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), now);
            agent.feed("s", &hook("SubagentStart", Some("b"), json!({})), now);
            agent.feed("s", &tool("PreToolUse", Some("a"), "Read"), now);
            if !first {
                agent.feed("s", &idle("a", "first"), now);
                agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), now);
            }
            for event in ends {
                agent.feed("s", event, now);
            }
            (agent.message("s"), agent.displayed(), agent.subagents)
        };
        let ends = turn_ends("a", "researcher");
        for first in [true, false] {
            let results = ends.clone().map(|ends| team(&ends, first));
            assert_eq!(results[0], results[1], "first turn: {first}");
            assert_eq!(results[1], results[2], "first turn: {first}");
            let (_, state, subagents) = &results[0];
            // The other teammate still works, so the agent is with subagents; the idle one
            // is listed after it, named, with nothing to do.
            assert_eq!(*state, WithSubagents);
            assert_eq!(
                subagents
                    .iter()
                    .map(|s| (s.id.as_str(), s.state, s.teammate_name.as_deref()))
                    .collect::<Vec<_>>(),
                [("b", Working, None), ("a", Idle, Some("researcher"))]
            );
            assert_eq!(subagents[1].activity, None);
        }
    }

    #[test]
    fn an_idle_teammate_is_not_at_work_and_is_woken_by_its_next_start() {
        let start = Instant::now();
        for ends in turn_ends("a", "researcher") {
            let mut agent = Agent::new(1, start, 0);
            agent.feed("s", &hook("UserPromptSubmit", None, json!({})), start);
            agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), start);
            assert_eq!(shown(&agent).0, WithSubagents);
            for event in &ends {
                agent.feed("s", event, start);
            }
            // Not "with subagents": the agent's own state shows, and silence does not make the
            // teammate wait for you (nor does an interrupt).
            assert_eq!(shown(&agent), (Working, vec![("a".into(), Idle)]));
            agent.reconcile("s", SILENCE, start, start + SILENCE);
            assert_eq!(shown(&agent), (WaitingYou, vec![("a".into(), Idle)]));
            agent.feed("s", &hook("UserPromptSubmit", None, json!({})), start);
            agent.interrupt("s", start);
            assert_eq!(shown(&agent), (WaitingYou, vec![("a".into(), Idle)]));
            // Woken by a message: it works again, keeps its name and shows on its agent.
            agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), start);
            assert_eq!(shown(&agent).1, [("a".into(), Working)]);
            assert_eq!(
                agent.subagents[0].teammate_name.as_deref(),
                Some("researcher")
            );
            agent.feed("s", &hook("UserPromptSubmit", None, json!({})), start);
            assert_eq!(shown(&agent).0, WithSubagents);
            // Its own `SessionEnd` takes it off, and it starts over as an unknown subagent.
            agent.feed("s", &hook("SessionEnd", Some("a"), json!({})), start);
            assert_eq!(shown(&agent), (Working, vec![]));
            assert!(agent.teammates.is_empty());
            agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), start);
            agent.feed("s", &hook("SubagentStop", Some("a"), json!({})), start);
            assert_eq!(shown(&agent), (Working, vec![]));
        }
    }

    #[test]
    fn an_idle_teammate_ignores_the_background_task_lists() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &idle("a", "researcher"), now);
        agent.feed("s", &stop_with("Stop", None, &[]), now);
        agent.feed("s", &stop_with("SubagentStop", Some("a"), &[]), now);
        assert_eq!(shown(&agent), (WaitingYou, vec![("a".into(), Idle)]));
        assert!(agent.waiting.is_empty());
    }

    /// A subagent's `StopFailure` (an API error ended its run), with no `agent_type`.
    fn failed(sub: &str) -> AgentEvent {
        let payload = json!({"session_id": "s", "agent_id": sub, "error": "rate_limit"});
        ClaudeCode.translate("StopFailure", Some("1".into()), payload)
    }

    #[test]
    fn a_subagent_that_fails_without_subagent_stop_leaves() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &hook("UserPromptSubmit", None, json!({})), now);
        for sub in ["a", "b"] {
            agent.feed("s", &hook("SubagentStart", Some(sub), json!({})), now);
        }
        // Its failure ends it: it leaves, and the agent's own state is not changed by it.
        assert!(agent.feed("s", &failed("a"), now).is_some());
        assert_eq!(shown(&agent), (WithSubagents, vec![("b".into(), Working)]));
        assert_eq!(agent.state, Working);
        // A failure of one never listed does not list it in error.
        assert_eq!(agent.feed("s", &failed("z"), now), None);
        agent.feed("s", &hook("SubagentStop", Some("b"), json!({})), now);
        agent.feed("s", &hook("Stop", None, json!({})), now);
        assert_eq!(shown(&agent), (WaitingYou, vec![]));
        assert!(agent.stamps.keys().all(Option::is_none));
    }

    #[test]
    fn a_failed_subagent_still_in_background_tasks_stays_until_they_end() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        for sub in ["a", "b"] {
            agent.feed("s", &hook("SubagentStart", Some(sub), json!({})), now);
        }
        agent.feed("s", &launched("a", "backgroundTaskId", "t1"), now);
        agent.feed("s", &tool("PermissionRequest", Some("a"), "x"), now);
        agent.feed("s", &failed("a"), now);
        assert_eq!(agent.subagents[0].activity, None);
        // Its launch may still wake it (5.10): it waits, working, without pruning others.
        assert_eq!(
            shown(&agent),
            (
                WithSubagents,
                vec![("a".into(), Working), ("b".into(), Working)]
            )
        );
        assert!(agent.waiting.contains("a"));
        agent.feed("s", &stop_with("Stop", None, &["t1"]), now);
        assert_eq!(shown(&agent).1.len(), 2);
        agent.feed("s", &stop_with("Stop", None, &[]), now);
        assert_eq!(shown(&agent).1, [("b".into(), Working)]);
    }

    #[test]
    fn a_teammate_that_fails_stays_listed_in_error() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &idle("a", "researcher"), now);
        agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), now);
        agent.feed("s", &failed("a"), now);
        assert_eq!(shown(&agent), (Error, vec![("a".into(), Error)]));
        assert!(agent.waiting.is_empty());
    }

    #[test]
    fn a_teammate_that_waited_on_its_launch_goes_idle_and_stops_waiting() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &launched("a", "taskId", "t1"), now);
        agent.feed("s", &stop_with("SubagentStop", Some("a"), &["t1"]), now);
        assert!(agent.waiting.contains("a"));
        agent.feed("s", &idle("a", "researcher"), now);
        assert!(agent.waiting.is_empty());
        agent.feed("s", &stop_with("Stop", None, &[]), now);
        assert_eq!(shown(&agent), (WaitingYou, vec![("a".into(), Idle)]));
    }

    #[test]
    fn a_late_teammate_idle_does_not_put_a_woken_teammate_to_rest() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        let at = |agent: &mut Agent, event: &AgentEvent, sent| {
            agent.apply("s", event, sent, now, &|_| None)
        };
        at(&mut agent, &hook("SubagentStart", Some("a"), json!({})), 1);
        at(&mut agent, &hook("SubagentStart", Some("b"), json!({})), 2);
        at(&mut agent, &tool("PreToolUse", Some("a"), "Read"), 20);
        // Sent before the wake, delivered after it: its name and that it is a teammate stay,
        // its state, its activity and its place in the list do not change.
        at(&mut agent, &idle("a", "researcher"), 10);
        let subs = vec![("a".into(), Working), ("b".into(), Working)];
        assert_eq!(shown(&agent).1, subs);
        assert_eq!(activities(&agent).1, [Some("Read"), None]);
        assert_eq!(
            agent.subagents[0].teammate_name.as_deref(),
            Some("researcher")
        );
        // So its next `SubagentStop` rests it, but a late one does not.
        at(&mut agent, &hook("SubagentStop", Some("a"), json!({})), 15);
        assert_eq!(shown(&agent).1, subs);
        at(&mut agent, &hook("SubagentStop", Some("a"), json!({})), 30);
        let rest = vec![("a".into(), Idle), ("b".into(), Working)];
        assert_eq!(shown(&agent).1, rest);
    }

    #[test]
    fn a_teammate_idle_without_an_agent_id_changes_nothing_of_the_agent() {
        let now = Instant::now();
        let bare = hook("TeammateIdle", None, json!({"teammate_name": "researcher"}));
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &tool("PreToolUse", None, "Run tests"), now);
        assert_eq!(agent.feed("s", &bare, now), None);
        assert_eq!(activities(&agent).0, Some("Run tests"));
        assert_eq!(shown(&agent), (Working, vec![]));
        // A compaction under way still gives back what it interrupted.
        agent.feed("s", &hook("PreCompact", None, json!({})), now);
        assert_eq!(agent.feed("s", &bare, now), None);
        agent.feed("s", &hook("PostCompact", None, json!({})), now);
        assert_eq!(activities(&agent).0, Some("Run tests"));
    }

    #[test]
    fn idle_teammates_count_in_the_cap_and_a_nameless_event_keeps_the_name() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        for n in 0..MAX_SUBAGENTS {
            let sent = agent.feed("s", &idle(&n.to_string(), "t"), now);
            assert!(sent.is_some());
        }
        assert_eq!(agent.feed("s", &idle("last", "t"), now), None);
        assert_eq!(shown(&agent).1.len(), MAX_SUBAGENTS);
        assert_eq!(agent.teammates.len(), MAX_SUBAGENTS);
        assert!(!agent.teammates.contains("last"));
        // An event without a name keeps the one known.
        agent.feed("s", &hook("SubagentStart", Some("0"), json!({})), now);
        assert_eq!(agent.subagents[MAX_SUBAGENTS - 1].id, "31");
        assert_eq!(agent.subagents[0].teammate_name.as_deref(), Some("t"));
        // Going idle moves only that one to the end of the list.
        agent.feed("s", &idle("1", "t"), now);
        let ids: Vec<&str> = agent.subagents.iter().map(|s| s.id.as_str()).collect();
        assert_eq!((ids[0], ids[1], ids[MAX_SUBAGENTS - 1]), ("0", "2", "1"));
    }

    #[test]
    fn the_agent_finishes_when_it_waits_with_no_teammate_working() {
        use Alert::*;
        let now = Instant::now();
        // Its turn ends with one idle already: it finished, in every order.
        for ends in turn_ends("a", "researcher") {
            let mut agent = Agent::new(1, now, 0);
            agent.feed("s", &hook("UserPromptSubmit", None, json!({})), now);
            agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), now);
            for event in &ends {
                agent.feed("s", event, now);
            }
            let done = alerts(agent.feed("s", &hook("Stop", None, json!({})), now));
            assert_eq!(done, Some((Some(Finished), false)));
            assert!(pending(&agent));
        }
        // Its turn ends with a teammate at work: quiet. The teammate rests, which alerts
        // nothing; the next `Stop` does, though a wake that only answers in text shows no change.
        for ends in turn_ends("a", "researcher") {
            let mut agent = Agent::new(1, now, 0);
            agent.feed("s", &hook("UserPromptSubmit", None, json!({})), now);
            agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), now);
            let quiet = alerts(agent.feed("s", &hook("Stop", None, json!({})), now));
            assert_eq!(quiet, Some((None, false)));
            assert!(!pending(&agent));
            for event in &ends {
                let sent = alerts(agent.feed("s", event, now));
                assert!(sent.is_none_or(|(alert, _)| alert.is_none()));
            }
            assert!(!pending(&agent));
            let done = alerts(agent.feed("s", &hook("Stop", None, json!({})), now));
            assert_eq!(done, Some((Some(Finished), false)));
            assert!(pending(&agent));
            // Once: another `Stop` says nothing.
            assert_eq!(agent.feed("s", &hook("Stop", None, json!({})), now), None);
        }
        // With another teammate still at work, that `Stop` stays quiet.
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), now);
        agent.feed("s", &hook("SubagentStart", Some("b"), json!({})), now);
        agent.feed("s", &hook("Stop", None, json!({})), now);
        agent.feed("s", &idle("a", "researcher"), now);
        assert_eq!(agent.feed("s", &hook("Stop", None, json!({})), now), None);
        assert!(!pending(&agent));
        // Only a `Stop` of the agent gives it: another event of the agent does not.
        agent.feed("s", &idle("b", "tester"), now);
        assert!(!pending(&agent));
        let other = notification("auth_success");
        assert_eq!(agent.feed("s", &other, now), None);
        assert!(!pending(&agent));
        // An interrupt holds nothing back: the `Stop` after it stays quiet.
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &hook("UserPromptSubmit", None, json!({})), now);
        agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), now);
        agent.interrupt("s", now);
        agent.feed("s", &idle("a", "researcher"), now);
        assert_eq!(agent.feed("s", &hook("Stop", None, json!({})), now), None);
        assert!(!pending(&agent));
    }

    #[test]
    fn background_launches_are_limited_in_number_and_id_length() {
        let now = Instant::now();
        let kept = |launches: usize, live: &str| {
            let mut agent = Agent::new(1, now, 0);
            agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), now);
            for n in 0..launches {
                let task = format!("t{n}");
                agent.feed("s", &launched("a", "backgroundTaskId", &task), now);
            }
            agent.feed("s", &stop_with("SubagentStop", Some("a"), &[live]), now);
            !shown(&agent).1.is_empty()
        };
        assert!(kept(MAX_LAUNCHED, "t0"));
        assert!(!kept(MAX_LAUNCHED + 1, "t0"));
        assert!(kept(MAX_LAUNCHED + 1, &format!("t{MAX_LAUNCHED}")));
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), now);
        let long = "x".repeat(MAX_ID + 1);
        agent.feed("s", &launched("a", "taskId", &long), now);
        agent.feed("s", &stop_with("SubagentStop", Some("a"), &[&long]), now);
        assert!(shown(&agent).1.is_empty());
        agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), now);
        agent.feed("s", &launched("a", "taskId", &long[1..]), now);
        agent.feed(
            "s",
            &stop_with("SubagentStop", Some("a"), &[&long[1..]]),
            now,
        );
        assert_eq!(shown(&agent).1.len(), 1);
    }

    /// A Bash `run_in_background` `PostToolUse` (SYNTHETIC, as `hive::slim` forwards it).
    fn background_launch(sub: Option<&str>, task: &str, command: &str) -> AgentEvent {
        hook(
            "PostToolUse",
            sub,
            json!({
                "tool_name": "Bash",
                "tool_input": {"command": command, "description": "Run", "run_in_background": true},
                "tool_response": {"backgroundTaskId": task},
            }),
        )
    }

    /// The agent's background commands as `agent_state` lists them, after checking `sent` is
    /// that message.
    fn listed(agent: &Agent, sent: &Option<Control>) -> Vec<(String, Option<String>, bool)> {
        assert_eq!(sent.as_ref(), Some(&agent.message("s")));
        let background = agent.background.listed().into_iter();
        background
            .map(|c| (c.id, c.by, c.ended.is_some()))
            .collect()
    }

    #[test]
    fn background_commands_are_listed_until_a_list_without_them_ends_them_quietly() {
        let start = Instant::now();
        let mut agent = Agent::new(4, start, 1_000);
        let own = agent.feed("s", &background_launch(None, "b1", "sleep 20"), start);
        assert_eq!(listed(&agent, &own), [("b1".into(), None, false)]);
        agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), start);
        let sub = agent.feed("s", &background_launch(Some("a"), "b2", "make"), start);
        assert_eq!(
            listed(&agent, &sub),
            [
                ("b1".into(), None, false),
                ("b2".into(), Some("a".into()), false)
            ]
        );
        assert!(agent.finished("s").is_empty());
        // The turn ends with only b2 running: b1 ended, and says so once.
        let later = start + Duration::from_secs(12);
        let tasks = json!([{"id": "b2", "type": "shell", "status": "running", "command": "make"}]);
        let stop = agent.feed(
            "s",
            &hook("Stop", None, json!({"background_tasks": tasks})),
            later,
        );
        assert_eq!(
            listed(&agent, &stop),
            [
                ("b1".into(), None, true),
                ("b2".into(), Some("a".into()), false)
            ]
        );
        assert_eq!(
            agent.finished("s"),
            [Control::BackgroundFinished {
                agent: "s".into(),
                id: "b1".into(),
                kind: hive_protocol::BackgroundKind::Shell,
                command: "sleep 20".into(),
                description: Some("Run".into()),
                by: None,
                status: hive_protocol::BackgroundStatus::Unknown,
                exit: None,
                secs: 12,
                alert: BackgroundAlert::Quiet,
                notify: false,
                quiet: false,
            }]
        );
        assert!(agent.finished("s").is_empty());
        // Ten seconds later it leaves the row.
        assert_eq!(agent.expire("s", later + Duration::from_secs(9)), None);
        let gone = agent.expire("s", later + Duration::from_secs(10));
        assert_eq!(
            listed(&agent, &gone),
            [("b2".into(), Some("a".into()), false)]
        );
        assert_eq!(agent.expire("s", later + Duration::from_secs(60)), None);
    }

    #[test]
    fn a_failed_background_command_notifies_only_out_of_view() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &background_launch(None, "b1", "x"), now);
        agent.feed("s", &background_launch(None, "b2", "y"), now);
        let failed = hive_protocol::BackgroundStatus::Failed;
        agent.background.end("b1", failed, Some(2), 0, now);
        agent.watched = true;
        agent.background.end("b2", failed, None, 0, now);
        // Watched when the message is made: in view, no OS notification.
        let quiet = |m: &Control| {
            let alert = BackgroundAlert::Failed;
            matches!(m, Control::BackgroundFinished { alert: a, notify: false, .. } if *a == alert)
        };
        let notified = agent.finished("s");
        assert_eq!(notified.len(), 2);
        assert!(notified.iter().all(quiet));
        agent.feed("s", &background_launch(None, "b3", "z"), now);
        agent.watched = false;
        agent
            .background
            .end("b3", hive_protocol::BackgroundStatus::Failed, None, 0, now);
        let out = agent.finished("s");
        assert!(matches!(
            out[..],
            [Control::BackgroundFinished { notify: true, .. }]
        ));
        agent.feed("s", &background_launch(None, "b4", "z"), now);
        agent
            .background
            .end("b4", hive_protocol::BackgroundStatus::Stopped, None, 0, now);
        let out = agent.finished("s");
        assert!(matches!(
            out[..],
            [Control::BackgroundFinished { notify: false, .. }]
        ));
    }

    #[test]
    fn a_late_launch_still_counts_and_the_session_end_drops_them_all_silently() {
        let now = Instant::now();
        let mut agent = Agent::new(1, now, 0);
        let none = |_: &str| None;
        agent.apply(
            "s",
            &hook("UserPromptSubmit", None, json!({})),
            50,
            now,
            &none,
        );
        // Older than the last event applied: its state is not applied, its launch is.
        let late = agent.apply("s", &background_launch(None, "b1", "x"), 40, now, &none);
        assert_eq!(listed(&agent, &late), [("b1".into(), None, false)]);
        // A subagent's `SessionEnd` keeps the commands; the agent's own drops them, unsent.
        agent.feed("s", &background_launch(Some("a"), "b2", "y"), now);
        agent.apply(
            "s",
            &hook("SessionEnd", Some("a"), json!({})),
            60,
            now,
            &none,
        );
        assert_eq!(agent.background.listed().len(), 2);
        agent.apply("s", &stop_with("Stop", None, &[]), 70, now, &none);
        let end = agent.apply("s", &hook("SessionEnd", None, json!({})), 80, now, &none);
        assert!(
            matches!(end, Some(Control::AgentState { ref background, .. }) if background.is_empty())
        );
        assert!(agent.finished("s").is_empty());
    }

    /// The owner.
    const ME: Who = None;

    fn bob() -> Who {
        Some("bob".into())
    }

    fn people(who: &[Who]) -> HashSet<Who> {
        who.iter().cloned().collect()
    }

    /// An agent that just finished its turn, unseen.
    fn waiting(now: Instant) -> Agent {
        let mut agent = Agent::working(1, now);
        agent.feed("s", &hook("Stop", None, json!({})), now);
        assert_eq!(shown(&agent).0, WaitingYou);
        agent
    }

    #[test]
    fn a_mark_ends_when_the_agent_works_or_asks_and_only_a_reminder_outlives_a_quiet_change() {
        let now = Instant::now();
        let remind = Mark::Remind { at_ms: 10 };
        // The state it rests in, by the event that led there; what comes next; and whether its
        // reminder stays. A kept or due one never does.
        let stop = || hook("Stop", None, json!({}));
        let failed = || hook("StopFailure", None, json!({}));
        let ask = || hook("PermissionRequest", None, json!({"tool_name": "Bash"}));
        let prompt = || hook("UserPromptSubmit", None, json!({}));
        let idle = || notification("idle_prompt");
        let table = [
            (stop(), prompt(), false),
            (stop(), ask(), false),
            (stop(), failed(), false),
            (failed(), idle(), true),
            (failed(), prompt(), false),
            (ask(), call("PostToolUse", "Bash", json!({})), false),
            // Resumed (idle), then an idle notice.
            (notification("other"), idle(), true),
        ];
        for (rests, next, stays) in table {
            for mark in [Mark::Kept, Mark::Due, remind] {
                let mut agent = Agent::new(1, now, 0);
                agent.feed("s", &rests, now);
                assert!(agent.rests());
                agent.mark(ME, Some(mark));
                agent.feed("s", &next, now);
                let left = stays && mark == remind;
                let want = left.then_some(&mark);
                assert_eq!(agent.marks().get(&ME), want, "{rests:?} {next:?} {mark:?}");
            }
        }
        // The dialog declined: the reminder of it stays.
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &ask(), now);
        agent.mark(ME, Some(remind));
        agent.interrupt("s", now).unwrap();
        assert_eq!(agent.marks().get(&ME), Some(&remind));
        // Nothing shown changed: every mark stays.
        let mut agent = waiting(now);
        agent.mark(ME, Some(Mark::Kept));
        assert_eq!(agent.feed("s", &idle(), now), None);
        assert_eq!(agent.marks().get(&ME), Some(&Mark::Kept));
    }

    #[test]
    fn a_turn_that_really_finished_ends_the_marks_even_when_nothing_shown_changed() {
        let now = Instant::now();
        let mut agent = Agent::working(1, now);
        agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), now);
        // Its turn ends with the subagent at work: the alert is held back (13.3).
        let stop = hook("Stop", None, json!({}));
        agent.feed("s", &stop, now);
        agent.mark(ME, Some(Mark::Remind { at_ms: 10 }));
        agent.feed("s", &hook("SubagentStop", Some("a"), json!({})), now);
        assert_eq!(agent.marks().len(), 1);
        let sent = agent.feed("s", &stop, now).unwrap();
        assert_eq!(field(&sent, "alert"), Some(Alert::Finished));
        assert!(agent.marks().is_empty());
    }

    #[test]
    fn only_an_agent_that_does_not_work_may_be_marked() {
        let now = Instant::now();
        assert!(Agent::new(1, now, 0).rests());
        assert!(waiting(now).rests());
        assert!(!Agent::working(1, now).rests());
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &hook("SubagentStart", Some("a"), json!({})), now);
        assert!(!agent.rests());
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &hook("SessionEnd", None, json!({})), now);
        assert!(!agent.rests());
    }

    #[test]
    fn each_person_has_their_own_mark_the_last_they_asked_for() {
        let mut agent = waiting(Instant::now());
        agent.mark(ME, None);
        agent.mark(ME, Some(Mark::Kept));
        agent.mark(ME, Some(Mark::Remind { at_ms: 11 }));
        agent.mark(bob(), Some(Mark::Kept));
        let both = [(ME, Mark::Remind { at_ms: 11 }), (bob(), Mark::Kept)];
        assert_eq!(*agent.marks(), Marks::from(both));
        agent.mark(ME, None);
        assert_eq!(*agent.marks(), Marks::from([(bob(), Mark::Kept)]));
        agent.mark(ME, Some(Mark::Kept));
        agent.mark(Some("carol".into()), Some(Mark::Kept));
        agent.forget_people(&|login| login == "bob");
        let left = Marks::from([(bob(), Mark::Kept), (ME, Mark::Kept)]);
        assert_eq!(*agent.marks(), left);
    }

    #[test]
    fn a_reminder_is_due_from_its_time_until_it_came() {
        let mut agent = waiting(Instant::now());
        agent.mark(ME, Some(Mark::Remind { at_ms: 10 }));
        agent.mark(bob(), Some(Mark::Remind { at_ms: 20 }));
        agent.mark(Some("carol".into()), Some(Mark::Kept));
        let due = |agent: &Agent, now_ms| {
            let due = agent.due(now_ms).map(|(who, at_ms)| (who.clone(), at_ms));
            due.collect::<Vec<_>>()
        };
        assert_eq!(due(&agent, 9), []);
        assert_eq!(due(&agent, 10), [(ME, 10)]);
        assert_eq!(due(&agent, 20), [(ME, 10), (bob(), 20)]);
        agent.remind(&ME, &people(&[]));
        assert_eq!(agent.marks().get(&ME), Some(&Mark::Due));
        assert_eq!(due(&agent, 20), [(bob(), 20)]);
        // Bob has it in view: seen as it comes.
        agent.remind(&bob(), &people(&[bob()]));
        assert_eq!(agent.marks().get(&bob()), None);
        assert_eq!(agent.marks().get(&ME), Some(&Mark::Due));
    }

    #[test]
    fn a_reminder_that_came_is_pending_until_looked_at_but_a_dialog_stays() {
        let now = Instant::now();
        let mut agent = waiting(now);
        let set = |agent: &mut Agent| {
            agent.mark(ME, Some(Mark::Due));
            agent.mark(bob(), Some(Mark::Kept));
        };
        set(&mut agent);
        assert!(!agent.looked_at(&people(&[bob()])));
        assert!(agent.looked_at(&people(&[ME, bob()])));
        assert_eq!(*agent.marks(), Marks::from([(bob(), Mark::Kept)]));
        // Idle (a resumed session) as well.
        let mut agent = Agent::new(1, now, 0);
        set(&mut agent);
        assert!(agent.looked_at(&people(&[ME])));
        let ask = hook("PermissionRequest", None, json!({"tool_name": "Bash"}));
        let mut agent = Agent::new(1, now, 0);
        agent.feed("s", &ask, now);
        set(&mut agent);
        assert!(!agent.looked_at(&people(&[ME])));
        assert_eq!(agent.marks().get(&ME), Some(&Mark::Due));
    }

    #[test]
    fn a_reminder_alerts_as_entering_the_state_does_and_an_idle_one_as_waiting() {
        let now = Instant::now();
        let alert = |agent: &Agent| field(&agent.reminder("s"), "alert");
        assert_eq!(alert(&waiting(now)), Some(Alert::Waiting));
        assert_eq!(alert(&Agent::new(1, now, 0)), Some(Alert::Waiting));
        let mut failed = Agent::new(1, now, 0);
        failed.feed("s", &hook("StopFailure", None, json!({})), now);
        assert_eq!(alert(&failed), Some(Alert::Action));
    }
}

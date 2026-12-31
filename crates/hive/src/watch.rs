//! Detects a `claude` running in a Hive terminal without Hive's hooks (for example
//! started by absolute path, bypassing the wrapper): it never sends `SessionStart`.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use crate::procs::Proc;

/// How often terminals are checked.
pub const INTERVAL: Duration = Duration::from_secs(1);

/// How long a `claude` may run before its `SessionStart` is considered missing.
pub const UNHOOKED_AFTER: Duration = Duration::from_secs(5);

/// What a tick has to tell of its terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// A `claude` runs without Hive's hooks.
    Unhooked,
    /// The one told of ended, or its hooks came after all (39.14).
    Over,
}

/// Per-terminal detector state.
#[derive(Debug, Default)]
pub struct Watch {
    claude_since: Option<Instant>,
    hooked: bool,
    warned: bool,
}

impl Watch {
    /// A `SessionStart` arrived from this terminal.
    pub fn hooked(&mut self) {
        self.hooked = true;
    }

    /// Its app starts over (a reload): what it was told, it is told again.
    pub fn reattached(&mut self) {
        self.warned = false;
    }

    /// Updates the state: [`Change::Unhooked`] exactly once per unhooked `claude` run, then
    /// [`Change::Over`] once.
    pub fn tick(&mut self, claude_running: bool, now: Instant) -> Option<Change> {
        if !claude_running {
            return std::mem::take(self).warned.then_some(Change::Over);
        }
        let since = *self.claude_since.get_or_insert(now);
        if self.hooked {
            return std::mem::take(&mut self.warned).then_some(Change::Over);
        }
        let warn = !self.warned && now.duration_since(since) >= UNHOOKED_AFTER;
        self.warned |= warn;
        warn.then_some(Change::Unhooked)
    }

    /// A `claude` runs, unhooked, and may still be warned about, or its hooks came after the
    /// warning: it needs ticks even while its terminal is quiet.
    pub fn pending(&self) -> bool {
        self.claude_since.is_some() && self.hooked == self.warned
    }
}

/// Sessions with a process named `claude` in them.
pub fn claude_sessions(procs: &[Proc]) -> HashSet<i32> {
    procs
        .iter()
        .filter(|p| p.comm == "claude")
        .map(|p| p.session)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, millis: u64) -> Instant {
        start + Duration::from_millis(millis)
    }

    #[test]
    fn warns_once_when_no_session_start_arrives_in_time() {
        let start = Instant::now();
        let mut watch = Watch::default();
        assert_eq!(watch.tick(true, start), None);
        assert_eq!(watch.tick(true, at(start, 4_999)), None);
        assert_eq!(watch.tick(true, at(start, 5_000)), Some(Change::Unhooked));
        assert_eq!(watch.tick(true, at(start, 6_000)), None);
    }

    #[test]
    fn a_watch_is_pending_from_a_claude_run_until_hooked_or_warned() {
        let start = Instant::now();
        let mut watch = Watch::default();
        assert!(!watch.pending());
        watch.tick(true, start);
        assert!(watch.pending());
        watch.tick(true, at(start, 5_000));
        assert!(!watch.pending());
        watch.tick(false, at(start, 6_000));
        watch.tick(true, at(start, 7_000));
        assert!(watch.pending());
        watch.hooked();
        assert!(!watch.pending());
    }

    #[test]
    fn a_session_start_prevents_the_warning() {
        let start = Instant::now();
        let mut watch = Watch::default();
        assert_eq!(watch.tick(true, start), None);
        watch.hooked();
        assert_eq!(watch.tick(true, at(start, 10_000)), None);
    }

    #[test]
    fn a_session_start_after_the_warning_takes_it_back() {
        let start = Instant::now();
        let mut watch = Watch::default();
        watch.tick(true, start);
        assert_eq!(watch.tick(true, at(start, 5_000)), Some(Change::Unhooked));
        watch.hooked();
        // Told on the next tick, whether its terminal prints or not, and once.
        assert!(watch.pending());
        assert_eq!(watch.tick(true, at(start, 6_000)), Some(Change::Over));
        assert!(!watch.pending());
        assert_eq!(watch.tick(true, at(start, 12_000)), None);
        assert_eq!(watch.tick(false, at(start, 13_000)), None);
    }

    #[test]
    fn an_app_that_starts_over_is_told_again() {
        let start = Instant::now();
        let mut watch = Watch::default();
        watch.tick(true, start);
        assert_eq!(watch.tick(true, at(start, 5_000)), Some(Change::Unhooked));
        watch.reattached();
        assert!(watch.pending());
        assert_eq!(watch.tick(true, at(start, 6_000)), Some(Change::Unhooked));
        // Hooked meanwhile: it knows of nothing to take back.
        watch.reattached();
        watch.hooked();
        assert!(!watch.pending());
        assert_eq!(watch.tick(true, at(start, 7_000)), None);
    }

    #[test]
    fn a_new_claude_run_is_watched_from_scratch() {
        let start = Instant::now();
        let mut watch = Watch::default();
        watch.hooked();
        assert_eq!(watch.tick(true, start), None);
        // claude exits: the hook state and the timer reset.
        assert_eq!(watch.tick(false, at(start, 1_000)), None);
        assert_eq!(watch.tick(true, at(start, 2_000)), None);
        assert_eq!(watch.tick(true, at(start, 7_000)), Some(Change::Unhooked));
        // After a warned run ends, which is told once, the next unhooked run warns again.
        assert_eq!(watch.tick(false, at(start, 8_000)), Some(Change::Over));
        assert_eq!(watch.tick(false, at(start, 8_500)), None);
        assert_eq!(watch.tick(true, at(start, 9_000)), None);
        assert_eq!(watch.tick(true, at(start, 14_000)), Some(Change::Unhooked));
    }

    #[test]
    fn claude_sessions_are_found_by_process_name() {
        let proc = |pid, session, comm: &str| Proc {
            pid,
            pgrp: pid,
            session,
            comm: comm.into(),
        };
        let procs = [
            proc(1, 10, "fish"),
            proc(2, 10, "claude"),
            proc(3, 20, "node"),
            proc(4, 30, "claude"),
        ];
        assert_eq!(claude_sessions(&procs), HashSet::from([10, 30]));
    }
}

//! Agents that stop for one cause within a short time (36.11): the usage limit of an account
//! stops every agent on it, and one alert says so.
//!
//! A **cause** is a reason of the account or of the service ([`StopReason`]) on one account. A
//! **burst** is the stops of one cause, each less than [`WINDOW_MS`] after the one before. It is
//! kept twice:
//!
//! - for a **person**: its [`Group`], one row of the bell, connected or not;
//! - for an **app** of a person's: which agent alerted it, so the others of the burst are quiet
//!   there, and only there.
//!
//! Nothing waits: the first alert goes out at once, and no timer ends a burst. Pure: the caller
//! says when each stop was, by the wall clock.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use hive_protocol::StopReason;

use crate::reminders::Who;

/// A stop this long after the last one of its cause begins another burst.
pub const WINDOW_MS: u64 = 60_000;

/// The bursts remembered, of people and of apps each: past it, the oldest is forgotten, and its
/// next stop alerts as a first one.
pub const MOST: usize = 256;

/// What stopped an agent.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Cause {
    /// Its Claude config folder; none for the default account.
    pub account: Option<String>,
    pub reason: StopReason,
}

/// The agents of one person's burst: one row of their bell.
#[derive(Debug)]
pub struct Group {
    pub id: u64,
    /// More than one agent was ever in it.
    shared: AtomicBool,
}

impl Group {
    /// Whether more than one agent stopped in it.
    pub fn shared(&self) -> bool {
        self.shared.load(Ordering::Relaxed)
    }
}

/// An app of a person's: theirs and its key, so no teammate's app is ever taken for another's.
pub type App = (Who, String);

/// The bursts of every person and app. An agent is known by its terminal's channel.
#[derive(Debug, Default)]
pub struct Bursts {
    /// Each person's burst of a cause, with its first agent.
    groups: Recent<(Who, Cause), (Arc<Group>, u32)>,
    /// The agent that alerted each app last, for a cause.
    alerted: Recent<(App, Cause), u32>,
    /// The last group's id.
    last: u64,
}

impl Bursts {
    /// The group of `who`'s that `agent`, stopped by `cause` at `now_ms`, joins or begins. Ids go
    /// up from the time of the first, so a service started again does not give one twice.
    pub fn join(&mut self, who: Who, cause: &Cause, agent: u32, now_ms: u64) -> Arc<Group> {
        let key = (who, cause.clone());
        let live = self.groups.get(&key, now_ms).cloned();
        let (group, first) = live.unwrap_or_else(|| {
            self.last = now_ms.max(self.last + 1);
            let group = Group {
                id: self.last,
                shared: AtomicBool::new(false),
            };
            (Arc::new(group), agent)
        });
        group.shared.fetch_or(first != agent, Ordering::Relaxed);
        self.groups.put(key, (group.clone(), first), now_ms);
        group
    }

    /// Whether another agent of the burst `agent` stops in at `now_ms` alerted `app` already. An
    /// agent alone that fails again alerts again.
    pub fn alerted(&self, app: &App, cause: &Cause, agent: u32, now_ms: u64) -> bool {
        let last = self.alerted.get(&(app.clone(), cause.clone()), now_ms);
        last.is_some_and(|last| *last != agent)
    }

    /// `agent`'s stop was sent to `app`: it alerted it (`loud`), or was one more of a burst that
    /// did, which goes on.
    pub fn sent(&mut self, app: App, cause: &Cause, agent: u32, loud: bool, now_ms: u64) {
        let key = (app, cause.clone());
        let before = self.alerted.get(&key, now_ms).copied();
        if let Some(agent) = loud.then_some(agent).or(before) {
            self.alerted.put(key, agent, now_ms);
        }
    }
}

/// Values by key, each with when it was last put: one is there for [`WINDOW_MS`], and at most
/// [`MOST`] are kept.
#[derive(Debug)]
struct Recent<K, V>(HashMap<K, (u64, V)>);

impl<K, V> Default for Recent<K, V> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

/// Whether two moments are of one burst, whichever way the clock was set in between.
fn near(a: u64, b: u64) -> bool {
    a.abs_diff(b) < WINDOW_MS
}

impl<K: Hash + Eq + Clone, V> Recent<K, V> {
    fn get(&self, key: &K, now_ms: u64) -> Option<&V> {
        let (at, value) = self.0.get(key)?;
        near(*at, now_ms).then_some(value)
    }

    fn put(&mut self, key: K, value: V, now_ms: u64) {
        self.0.retain(|_, (at, _)| near(*at, now_ms));
        self.0.insert(key, (now_ms, value));
        if self.0.len() > MOST {
            let oldest = self.0.iter().min_by_key(|(_, (at, _))| *at);
            let oldest = oldest.map(|(key, _)| key.clone());
            oldest.and_then(|key| self.0.remove(&key));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: StopReason = StopReason::RateLimit;

    fn cause(account: Option<&str>, reason: StopReason) -> Cause {
        Cause {
            account: account.map(str::to_owned),
            reason,
        }
    }

    fn who(login: &str) -> Who {
        Some(login.to_owned())
    }

    #[test]
    fn stops_of_one_cause_each_within_the_window_of_the_last_are_one_group() {
        let mut bursts = Bursts::default();
        let limit = cause(None, LIMIT);
        let first = bursts.join(None, &limit, 1, 1_000);
        assert_eq!((first.id, first.shared()), (1_000, false));
        // The same agent again is still alone.
        assert_eq!(bursts.join(None, &limit, 1, 1_000).id, 1_000);
        assert!(!first.shared());
        let mut at = 1_000;
        for agent in 2..5 {
            at += WINDOW_MS - 1;
            assert_eq!(bursts.join(None, &limit, agent, at).id, 1_000);
            assert!(first.shared());
        }
        // The first again: still shared.
        assert!(bursts.join(None, &limit, 1, at).shared());
        let late = bursts.join(None, &limit, 5, at + WINDOW_MS);
        assert_eq!((late.id, late.shared()), (at + WINDOW_MS, false));
        // The clock set back a little is the same burst; by a window, another.
        assert_eq!(bursts.join(None, &limit, 6, at + 1).id, late.id);
        let back = bursts.join(None, &limit, 7, 5);
        assert_eq!(back.id, late.id + 1);
    }

    #[test]
    fn another_account_reason_or_person_is_another_group() {
        let mut bursts = Bursts::default();
        let ids: Vec<u64> = [
            (None, cause(None, LIMIT)),
            (None, cause(Some("/work"), LIMIT)),
            (None, cause(None, StopReason::ServerError)),
            (who("bob"), cause(None, LIMIT)),
        ]
        .into_iter()
        .map(|(who, cause)| bursts.join(who, &cause, 1, 7).id)
        .collect();
        assert_eq!(ids, [7, 8, 9, 10]);
    }

    #[test]
    fn an_app_is_alerted_once_a_burst_and_again_by_the_agent_that_alerted_it() {
        let mut bursts = Bursts::default();
        let limit = cause(None, LIMIT);
        let app = |login: Who, app: &str| (login, app.to_owned());
        let desk = app(None, "desk");
        assert!(!bursts.alerted(&desk, &limit, 1, 10));
        // One it did not alert (in view) begins nothing.
        bursts.sent(desk.clone(), &limit, 1, false, 10);
        assert!(!bursts.alerted(&desk, &limit, 2, 10));
        bursts.sent(desk.clone(), &limit, 1, true, 10);
        assert!(bursts.alerted(&desk, &limit, 2, 10));
        assert!(!bursts.alerted(&desk, &limit, 1, 10));
        // Only that app, that person, that cause.
        for other in [app(None, "laptop"), app(who("bob"), "desk")] {
            assert!(!bursts.alerted(&other, &limit, 2, 10), "{other:?}");
        }
        let work = cause(Some("/work"), LIMIT);
        assert!(!bursts.alerted(&desk, &work, 2, 10));
        // A quiet one goes on with the burst, still the first's.
        let next = 10 + WINDOW_MS - 1;
        bursts.sent(desk.clone(), &limit, 2, false, next);
        assert!(bursts.alerted(&desk, &limit, 3, next + WINDOW_MS - 1));
        assert!(!bursts.alerted(&desk, &limit, 1, next));
        assert!(!bursts.alerted(&desk, &limit, 3, next + WINDOW_MS));
        // Over: a quiet one begins nothing.
        bursts.sent(desk.clone(), &limit, 3, false, next + WINDOW_MS);
        assert!(!bursts.alerted(&desk, &limit, 4, next + WINDOW_MS));
    }

    #[test]
    fn what_is_over_is_forgotten_and_the_oldest_past_the_most() {
        let mut bursts = Bursts::default();
        let limit = cause(None, LIMIT);
        let app = |n: usize| (who("bob"), n.to_string());
        for n in 0..=MOST {
            bursts.sent(app(n), &limit, 1, true, n as u64);
            bursts.join(who(&n.to_string()), &limit, 1, n as u64);
        }
        let now = MOST as u64;
        assert_eq!(bursts.alerted.0.len(), MOST);
        assert_eq!(bursts.groups.0.len(), MOST);
        // The oldest gone alerts again; the others are still there.
        assert!(!bursts.alerted(&app(0), &limit, 2, now));
        assert!(bursts.alerted(&app(1), &limit, 2, now));
        bursts.sent(app(0), &limit, 1, true, now + WINDOW_MS);
        assert_eq!(bursts.alerted.0.len(), 1);
    }
}

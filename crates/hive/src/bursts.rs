//! Agents that stop for one cause within a short time (36.11): the usage limit of an account
//! stops every agent on it, and one alert says so.
//!
//! A **cause** is a reason of the account or of the service ([`StopReason`]) on one account. A
//! **burst** is a person's stops of one cause, each less than [`WINDOW_MS`] after the one before,
//! while one of its agents is still stopped. It is their [`Group`]: one row of their bell, with an
//! app connected or not, and what each of their apps was alerted of.
//!
//! Only the stopped agents hold their group ([`crate::states::Agent::group`]), so it is over with
//! the last of them. Nothing here is shared by two people, not even the count behind the ids: what
//! one is sent says nothing of another's agents.
//!
//! Nothing waits: the first alert goes out at once, and no timer ends a burst. Pure: the caller
//! says when each stop was, by the wall clock.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use hive_protocol::StopReason;

use crate::reminders::Who;

/// A stop this long after the last one of its cause begins another burst.
pub const WINDOW_MS: u64 = 60_000;

/// This long after a burst last alerted an app aloud, its next stop does again.
pub const LONGEST_MS: u64 = 600_000;

/// The apps a group remembers, the oldest alerted forgotten first, and the agents that may stop
/// quietly after one alert. Past either, a stop alerts.
pub const MOST: usize = 256;

/// What stopped an agent.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Cause {
    /// Its Claude config folder; none for the default account.
    pub account: Option<String>,
    pub reason: StopReason,
}

/// The agents of one person's burst: one row of their bell. An agent is known by its terminal's
/// channel, an app by its key.
#[derive(Debug)]
pub struct Group {
    pub id: u64,
    first: u32,
    heard: Mutex<Heard>,
}

#[derive(Debug, Default)]
struct Heard {
    /// More than one agent was ever in it.
    shared: bool,
    apps: HashMap<String, Aloud>,
}

/// The last time an app was alerted aloud of a group.
#[derive(Debug)]
struct Aloud {
    at: u64,
    /// The agents that stopped then and since.
    stopped: HashSet<u32>,
}

impl Group {
    fn heard(&self) -> MutexGuard<'_, Heard> {
        self.heard.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `app` needs no alert of `agent`'s stop at `now_ms`: another's said it, not long
    /// ago. One that stops again was sent back to work since, so it alerts.
    pub fn told(&self, app: &str, agent: u32, now_ms: u64) -> bool {
        self.heard().apps.get(app).is_some_and(|last| {
            last.at.abs_diff(now_ms) < LONGEST_MS
                && last.stopped.len() < MOST
                && !last.stopped.contains(&agent)
        })
    }

    /// Whether `app` needs no notice that an agent of it, still stopped, waits: it is one of
    /// several, and `app` was alerted of them.
    pub fn known(&self, app: &str) -> bool {
        let heard = self.heard();
        heard.shared && heard.apps.contains_key(app)
    }

    /// `agent`'s alert at `now_ms` was sent to `app`, aloud (`loud`) or not.
    pub fn sent(&self, app: String, agent: u32, loud: bool, now_ms: u64) {
        let apps = &mut self.heard().apps;
        if loud {
            let stopped = HashSet::from([agent]);
            apps.insert(
                app,
                Aloud {
                    at: now_ms,
                    stopped,
                },
            );
            if apps.len() > MOST {
                let oldest = apps.iter().min_by_key(|(_, last)| last.at);
                let oldest = oldest.map(|(app, _)| app.clone());
                oldest.and_then(|app| apps.remove(&app));
            }
        } else if let Some(last) = apps.get_mut(&app) {
            last.stopped.insert(agent);
        }
    }
}

/// The bursts of every person.
#[derive(Debug, Default)]
pub struct Bursts(HashMap<Who, Person>);

#[derive(Debug, Default)]
struct Person {
    /// Their last group's id.
    last: u64,
    /// Their burst of each cause, and when its last stop was.
    live: HashMap<Cause, (u64, Weak<Group>)>,
}

impl Bursts {
    /// The group of `who`'s that `agent`, stopped by `cause` at `now_ms`, joins or begins. Ids go
    /// up from the time of the first, so a service started again does not give one twice.
    pub fn join(&mut self, who: Who, cause: &Cause, agent: u32, now_ms: u64) -> Arc<Group> {
        let Person { last, live } = self.0.entry(who).or_default();
        // One moment is near another whichever way the clock was set in between.
        live.retain(|_, (at, group)| {
            at.abs_diff(now_ms) < WINDOW_MS && Weak::strong_count(group) > 0
        });
        let group = live.get(cause).and_then(|(_, group)| group.upgrade());
        let group = group.unwrap_or_else(|| {
            *last = now_ms.max(*last + 1);
            Arc::new(Group {
                id: *last,
                first: agent,
                heard: Mutex::default(),
            })
        });
        group.heard().shared |= group.first != agent;
        live.insert(cause.clone(), (now_ms, Arc::downgrade(&group)));
        group
    }

    /// Forgets the teammates `listed` refuses.
    pub fn forget_people(&mut self, listed: &dyn Fn(&str) -> bool) {
        (self.0).retain(|who, _| who.as_deref().is_none_or(listed));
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
        let shared = |group: &Group| group.heard().shared;
        let first = bursts.join(None, &limit, 1, 1_000);
        assert_eq!((first.id, shared(&first)), (1_000, false));
        // The same agent again is still alone.
        assert_eq!(bursts.join(None, &limit, 1, 1_000).id, 1_000);
        assert!(!shared(&first));
        let mut at = 1_000;
        for agent in 2..5 {
            at += WINDOW_MS - 1;
            assert_eq!(bursts.join(None, &limit, agent, at).id, 1_000);
            assert!(shared(&first));
        }
        // The first again: still shared.
        assert!(shared(&bursts.join(None, &limit, 1, at)));
        let late = bursts.join(None, &limit, 5, at + WINDOW_MS);
        assert_eq!((late.id, shared(&late)), (at + WINDOW_MS, false));
        // The clock set back a little is the same burst; by a window, another.
        assert_eq!(bursts.join(None, &limit, 6, at + 1).id, late.id);
        let back = bursts.join(None, &limit, 7, 5);
        assert_eq!(back.id, late.id + 1);
    }

    #[test]
    fn a_burst_is_over_with_the_last_of_its_agents_and_nothing_of_it_is_kept() {
        let mut bursts = Bursts::default();
        let limit = cause(None, LIMIT);
        let first = bursts.join(None, &limit, 1, 10);
        let second = bursts.join(None, &limit, 2, 11);
        drop(first);
        assert_eq!(bursts.join(None, &limit, 3, 12).id, 10);
        drop(second);
        let next = bursts.join(None, &limit, 4, 13);
        assert_eq!((next.id, next.heard().shared), (13, false));
        // Another cause's stop forgets those that are over.
        drop(next);
        let _server = bursts.join(None, &cause(None, StopReason::ServerError), 4, 14);
        assert_eq!(bursts.0[&None].live.len(), 1);
    }

    #[test]
    fn another_account_or_reason_is_another_group_and_a_persons_ids_are_their_own() {
        let mut bursts = Bursts::default();
        let stops = [
            (None, cause(None, LIMIT)),
            (None, cause(Some("/work"), LIMIT)),
            (None, cause(None, StopReason::ServerError)),
            (who("bob"), cause(None, LIMIT)),
        ];
        let join = |(who, cause)| bursts.join(who, &cause, 1, 7);
        let groups: Vec<_> = stops.into_iter().map(join).collect();
        assert_eq!(
            groups.iter().map(|g| g.id).collect::<Vec<_>>(),
            [7, 8, 9, 7]
        );
        // Off the list, all of theirs goes; the owner is always on it.
        bursts.forget_people(&|login| login == "bob");
        assert_eq!(bursts.0.len(), 2);
        bursts.forget_people(&|_| false);
        assert!(bursts.0.keys().eq([&None]));
    }

    /// A group that alerted "desk" aloud for the agent 1 at 10.
    fn alerted() -> Arc<Group> {
        let group = Bursts::default().join(None, &cause(None, LIMIT), 1, 10);
        // One it did not alert (in view) begins nothing.
        group.sent("desk".into(), 1, false, 10);
        assert!(!group.told("desk", 2, 10));
        group.sent("desk".into(), 1, true, 10);
        group
    }

    #[test]
    fn an_app_is_told_once_and_again_by_one_that_stops_again() {
        let group = alerted();
        assert!(group.told("desk", 2, 10));
        assert!(!group.told("laptop", 2, 10));
        // The one that alerted, and one quiet since: each was sent back to work.
        group.sent("desk".into(), 2, false, 11);
        assert!(!group.told("desk", 1, 12) && !group.told("desk", 2, 12));
        // Its alert says it for the others tried again with it.
        group.sent("desk".into(), 2, true, 12);
        assert!(group.told("desk", 1, 13) && !group.told("desk", 2, 13));
    }

    #[test]
    fn an_app_is_told_again_long_after_and_past_the_most() {
        let group = alerted();
        // Quiet ones since do not make it longer.
        group.sent("desk".into(), 2, false, LONGEST_MS);
        assert!(group.told("desk", 3, 10 + LONGEST_MS - 1));
        assert!(!group.told("desk", 3, 10 + LONGEST_MS));
        for agent in 2..MOST as u32 {
            group.sent("desk".into(), agent, false, 10);
        }
        assert!(group.told("desk", 1_000, 10));
        group.sent("desk".into(), 1_000, false, 10);
        assert!(!group.told("desk", 1_001, 10));
        // The oldest app is forgotten.
        for n in 1..=MOST as u64 {
            group.sent(n.to_string(), 1, true, 10 + n);
        }
        assert_eq!(group.heard().apps.len(), MOST);
        assert!(!group.heard().apps.contains_key("desk"));
    }

    #[test]
    fn an_app_knows_of_several_only_once_alerted() {
        let mut bursts = Bursts::default();
        let limit = cause(None, LIMIT);
        let group = bursts.join(None, &limit, 1, 10);
        group.sent("desk".into(), 1, true, 10);
        assert!(!group.known("desk"));
        bursts.join(None, &limit, 2, 10);
        assert!(group.known("desk") && !group.known("laptop"));
    }
}

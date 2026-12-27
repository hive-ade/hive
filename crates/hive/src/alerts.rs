//! Who an agent alerts on a shared service (29.16, D29.6, `docs/spike/multiplayer.md` §7): with
//! several people, alerting everyone for every agent is noise.
//!
//! An agent's `pending` and `notify` (5.6, 13.4, 15.6) are computed per app session: they are
//! true only for its **recipients**, and each recipient's own `view` makes the agent seen or
//! watched for that session alone.
//!
//! - The recipients are the sessions of its terminal's **driver** (the person typing, on every
//!   app they have connected), the sessions **following** the driver, and the sessions whose
//!   "Alert me for" is **every shared agent**.
//! - A driver who is not connected: the owner's sessions instead (and the others above).
//! - An agent with no terminal (the owner's own `claude`, known by its hooks only): the owner's
//!   sessions only.
//! - What a person asked of the agent (36.9) wins over all of it, for them alone: kept pending or
//!   a reminder that came, it is pending; reminded of later, it is not.
//! - A space the owner silenced (36.15) changes none of that: an alert of its agents is held back
//!   from the owner's sessions alone, `quiet` ([`held_back`]): its inbox item, with no tone and
//!   no notification.
//! - Of the agents that stop together for one cause ([`crate::bursts`], 36.11), the first alerts
//!   each app and the others are `quiet` there.
//! - Everyone else gets `pending: false`, `notify: false`: the state dot and the sidebar's
//!   propagated state, no sound, no notification, no bell count (#5).
//!
//! Pure: the daemon gives it the sessions as they are when the agent's state is sent.

use hive_protocol::Silence;

use crate::reminders::Mark;

/// Who a session is: the owner (their own apps) or a teammate, by login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Person<'a> {
    Owner,
    Guest(&'a str),
}

impl<'a> Person<'a> {
    /// Who `login` names: the owner when it is the owner's own login (`owner`), else a teammate.
    pub fn of(login: &'a str, owner: &str) -> Self {
        if login == owner {
            Self::Owner
        } else {
            Self::Guest(login)
        }
    }
}

/// The agent as it would alert one person who looks at nothing (`states::Agent`'s): its state
/// needs the user (`pending` before any session saw it), and this change alerts (`alert`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Alarm {
    pub pending: bool,
    pub alert: bool,
    /// Its state asks for an action: a permission, a plan, a question; or an error.
    pub action: bool,
    /// It is a reminder its person set, that came (36.9).
    pub reminds: bool,
}

/// One connected app session, as the alerts see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Session<'a, S> {
    pub id: S,
    pub person: Person<'a>,
    /// The person this session follows (29.15's `view.following`), if any.
    pub following: Option<Person<'a>>,
    /// Its "Alert me for: every shared agent" (`alert_for {every}`; default false).
    pub every: bool,
    /// This session saw the agent waiting for it (15.6): not pending for it any more.
    pub seen: bool,
    /// The agent's terminal is in this session's view of a focused window (5.6, 13.4).
    pub watched: bool,
    /// What its person asked of the agent (36.9).
    pub mark: Option<Mark>,
    /// The agent's space is silenced for its person (36.15).
    pub silence: Option<Silence>,
    /// Another agent stopped by the same cause just alerted this app (36.11).
    pub told: bool,
}

/// Whether an alert `alarm` says is held back from a recipient whose space is silenced as
/// `silence` says, or whom another agent of its burst alerted already (`told`): it stays an inbox
/// item, with no tone, Dock bounce or OS notification. The one place that decides it. A reminder
/// is its person's own request for that time, so none is held back.
pub fn held_back(alarm: Alarm, silence: Option<Silence>, told: bool) -> bool {
    let silenced = silence.is_some_and(|s| !(s.except_actions && alarm.action));
    (silenced || told) && !alarm.reminds
}

/// What one session is sent for the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Alerted {
    /// It is one of the agent's recipients: the change's tone and inbox item (its `alert`) are
    /// this session's too, even in view or seen.
    pub recipient: bool,
    pub pending: bool,
    pub notify: bool,
    /// Its person keeps the agent pending (36.9).
    pub kept: bool,
    /// Its person's reminder of the agent (36.9): its state neither counts nor alerts until
    /// then.
    pub remind_at: Option<u64>,
    /// Its alerts are held back ([`held_back`]): `notify` is false.
    pub quiet: bool,
    /// It alerts, and no silence holds it back: it begins or joins a burst (36.11). A reminder is
    /// no stop.
    pub joins: bool,
}

/// The agent's `pending` and `notify` for each of `sessions`, in their order. `driver` is its
/// terminal's driver, `None` for an agent with no terminal. The daemon passes only the sessions
/// this agent is sent to (the owner's, and the teammates' whose shared spaces hold it): `every`
/// never reaches past what a session may see.
pub fn targets<S: Copy>(
    alarm: Alarm,
    driver: Option<Person<'_>>,
    sessions: &[Session<'_, S>],
) -> Vec<(S, Alerted)> {
    let connected = |person: Person<'_>| sessions.iter().any(|s| s.person == person);
    // Who the alerts go to in the driver's place: the owner when the driver is gone.
    let alerted = driver.map(|d| if connected(d) { d } else { Person::Owner });
    let recipient = |s: &Session<'_, S>| match alerted {
        None => s.person == Person::Owner,
        Some(person) => s.person == person || s.following == Some(person) || s.every,
    };
    sessions
        .iter()
        .map(|s| {
            let to = recipient(s);
            let quiet = to && held_back(alarm, s.silence, s.told);
            let alerted = Alerted {
                recipient: to,
                // What they asked for themself holds whoever drives it.
                pending: match s.mark {
                    Some(Mark::Kept | Mark::Due) => true,
                    Some(Mark::Remind { .. }) => false,
                    None => to && alarm.pending && !s.seen,
                },
                notify: to && alarm.alert && !s.watched && !quiet,
                kept: s.mark == Some(Mark::Kept),
                remind_at: match s.mark {
                    Some(Mark::Remind { at_ms }) => Some(at_ms),
                    _ => None,
                },
                quiet,
                joins: to && alarm.alert && !alarm.reminds && !held_back(alarm, s.silence, false),
            };
            (s.id, alerted)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALICE: Person<'static> = Person::Guest("alice");
    const BOB: Person<'static> = Person::Guest("bob");
    const CAROL: Person<'static> = Person::Guest("carol");

    fn session(id: u8, person: Person<'static>) -> Session<'static, u8> {
        Session {
            id,
            person,
            following: None,
            every: false,
            seen: false,
            watched: false,
            mark: None,
            silence: None,
            told: false,
        }
    }

    /// The sessions `targets` alerts (pending and notified), for an alarm that does both.
    fn alerted(driver: Option<Person<'_>>, sessions: &[Session<'_, u8>]) -> Vec<u8> {
        let alarm = Alarm {
            pending: true,
            alert: true,
            ..Alarm::default()
        };
        let both = Alerted {
            recipient: true,
            pending: true,
            notify: true,
            kept: false,
            remind_at: None,
            quiet: false,
            joins: true,
        };
        let none = Alerted {
            recipient: false,
            pending: false,
            notify: false,
            kept: false,
            remind_at: None,
            quiet: false,
            joins: false,
        };
        let sent = targets(alarm, driver, sessions);
        assert_eq!(sent.len(), sessions.len());
        let ids = sent.iter().map(|(id, _)| *id);
        assert!(ids.eq(sessions.iter().map(|s| s.id)), "in their order");
        for (id, got) in &sent {
            assert!(*got == both || *got == none, "{id}: {got:?}");
        }
        (sent.into_iter())
            .filter(|(_, got)| *got == both)
            .map(|(id, _)| id)
            .collect()
    }

    #[test]
    fn an_agent_alerts_its_drivers_sessions_their_followers_and_those_alerted_for_every_one() {
        let owner = session(1, Person::Owner);
        let alice = session(2, ALICE);
        // Alice's second app.
        let alice_too = session(3, ALICE);
        let bob_following_alice = Session {
            following: Some(ALICE),
            ..session(4, BOB)
        };
        let carol_every = Session {
            every: true,
            ..session(5, CAROL)
        };
        let carol = session(6, CAROL);
        let all = [
            owner,
            alice,
            alice_too,
            bob_following_alice,
            carol_every,
            carol,
        ];
        // Each row: the driver and who is alerted.
        let table: [(Option<Person>, &[u8]); 4] = [
            (Some(ALICE), &[2, 3, 4, 5]),
            (Some(BOB), &[4, 5]),
            (Some(Person::Owner), &[1, 5]),
            // No terminal: the owner only, whatever the setting or following.
            (None, &[1]),
        ];
        for (driver, want) in table {
            assert_eq!(alerted(driver, &all), want, "driver {driver:?}");
        }
        // Following someone else is not following the driver.
        let bob_following_carol = Session {
            following: Some(CAROL),
            ..session(4, BOB)
        };
        assert_eq!(alerted(Some(ALICE), &[alice, bob_following_carol]), [2]);
        // Nobody connected: nobody.
        assert_eq!(alerted(Some(ALICE), &[]), [0u8; 0]);
    }

    #[test]
    fn a_login_names_the_owner_or_a_teammate() {
        assert_eq!(Person::of("me", "me"), Person::Owner);
        assert_eq!(Person::of("bob", "me"), BOB);
    }

    #[test]
    fn a_driver_not_connected_hands_the_alerts_to_the_owner() {
        let owner = session(1, Person::Owner);
        let bob_following_carol = Session {
            following: Some(CAROL),
            ..session(2, BOB)
        };
        let alice_every = Session {
            every: true,
            ..session(3, ALICE)
        };
        let following_owner = Session {
            following: Some(Person::Owner),
            ..session(4, BOB)
        };
        let all = [owner, bob_following_carol, alice_every, following_owner];
        assert_eq!(alerted(Some(CAROL), &all), [1, 3, 4]);
        // The owner gone too: those alerted for every agent, and the owner's followers.
        assert_eq!(alerted(Some(CAROL), &all[1..]), [3, 4]);
        // An owner who drives and is not connected is still the owner.
        assert_eq!(alerted(Some(Person::Owner), &all[1..]), [3, 4]);
    }

    #[test]
    fn each_session_sees_and_watches_the_agent_for_itself() {
        let alice_saw = Session {
            seen: true,
            ..session(1, ALICE)
        };
        let alice_watches = Session {
            watched: true,
            ..session(2, ALICE)
        };
        let alice = session(3, ALICE);
        let bob = session(4, BOB);
        let sessions = [alice_saw, alice_watches, alice, bob];
        let sent = |pending, alert| {
            let alarm = Alarm {
                pending,
                alert,
                ..Alarm::default()
            };
            let sent = targets(alarm, Some(ALICE), &sessions);
            let values = sent.iter().map(|(_, a)| (a.pending, a.notify));
            values.collect::<Vec<_>>()
        };
        // Seen by one session: not pending for it, still notified; watched by another: pending
        // there, not notified.
        assert_eq!(
            sent(true, true),
            [(false, true), (true, false), (true, true), (false, false)]
        );
        // A state that needs nobody, or a change that alerts nobody, is as it is for everyone.
        assert_eq!(
            sent(false, true),
            [(false, true), (false, false), (false, true), (false, false)]
        );
        assert_eq!(
            sent(true, false),
            [(false, false), (true, false), (true, false), (false, false)]
        );
        assert_eq!(sent(false, false), [(false, false); 4]);
        // Seen or watched, alice's sessions are still its recipients; bob's is not.
        let to = targets(Alarm::default(), Some(ALICE), &sessions);
        let to: Vec<bool> = to.iter().map(|(_, a)| a.recipient).collect();
        assert_eq!(to, [true, true, true, false]);
    }

    #[test]
    fn what_a_person_asked_of_the_agent_wins_for_them_whoever_drives_it() {
        let marked = |person, mark| Session {
            mark: Some(mark),
            seen: true,
            ..session(1, person)
        };
        let sent = |s, pending| {
            let alarm = Alarm {
                pending,
                ..Alarm::default()
            };
            let sent = targets(alarm, Some(ALICE), &[s, session(2, ALICE)]);
            // Alice's other app is as it was.
            assert_eq!(sent[1].1.pending, pending);
            (sent[0].1.pending, sent[0].1.kept, sent[0].1.remind_at)
        };
        for person in [ALICE, BOB] {
            for pending in [true, false] {
                assert_eq!(
                    sent(marked(person, Mark::Kept), pending),
                    (true, true, None)
                );
                assert_eq!(
                    sent(marked(person, Mark::Due), pending),
                    (true, false, None)
                );
                let remind = marked(person, Mark::Remind { at_ms: 7 });
                assert_eq!(sent(remind, pending), (false, false, Some(7)));
            }
        }
        // Not seen yet, and reminded of: not pending.
        let unseen = Session {
            mark: Some(Mark::Remind { at_ms: 7 }),
            ..session(1, ALICE)
        };
        assert_eq!(sent(unseen, true), (false, false, Some(7)));
    }

    #[test]
    fn a_silence_holds_back_what_neither_asks_nor_reminds() {
        let silence = |except_actions| {
            Some(Silence {
                until_ms: None,
                except_actions,
            })
        };
        let alarm = |action, reminds| Alarm {
            action,
            reminds,
            ..Alarm::default()
        };
        // Each row: the silence, the state asks for an action, a reminder came, held back.
        let table = [
            (None, false, false, false),
            (None, true, false, false),
            (silence(true), false, false, true),
            (silence(true), true, false, false),
            (silence(false), false, false, true),
            (silence(false), true, false, true),
            (silence(true), false, true, false),
            (silence(false), true, true, false),
        ];
        for (silence, action, reminds, held) in table {
            let alarm = alarm(action, reminds);
            let back = |told| held_back(alarm, silence, told);
            assert_eq!(back(false), held, "{silence:?} {alarm:?}");
            // Another agent of its burst alerted already: held back, a reminder never.
            assert_eq!(back(true), !reminds, "{silence:?} {alarm:?}");
        }
    }

    #[test]
    fn a_silenced_recipient_keeps_the_agent_pending_and_only_theirs_is_quiet() {
        let silence = Some(Silence {
            until_ms: None,
            except_actions: true,
        });
        let owner = Session {
            silence,
            ..session(1, Person::Owner)
        };
        let bob_every = Session {
            every: true,
            ..session(2, BOB)
        };
        let alarm = Alarm {
            pending: true,
            alert: true,
            ..Alarm::default()
        };
        let sent = |alarm, driver| {
            let sent = targets(alarm, Some(driver), &[owner, bob_every]);
            let values = sent.iter().map(|(_, a)| (a.pending, a.notify, a.quiet));
            values.collect::<Vec<_>>()
        };
        let loud = (true, true, false);
        assert_eq!(sent(alarm, Person::Owner), [(true, false, true), loud]);
        let asks = Alarm {
            action: true,
            ..alarm
        };
        assert_eq!(sent(asks, Person::Owner), [loud, loud]);
        // Not a recipient: nothing alerts them, so nothing is held back.
        assert_eq!(sent(alarm, BOB), [(false, false, false), loud]);
    }

    #[test]
    fn a_stop_joins_a_burst_unless_a_silence_holds_it_back() {
        let silence = |except_actions| {
            Some(Silence {
                until_ms: None,
                except_actions,
            })
        };
        let stops = Alarm {
            pending: true,
            alert: true,
            action: true,
            reminds: false,
        };
        let reminds = Alarm {
            reminds: true,
            ..stops
        };
        let resent = Alarm {
            alert: false,
            ..stops
        };
        // Each row: the alarm, the silence, whether another agent told this app; then whether it
        // notifies, is quiet, and joins.
        let table = [
            (stops, None, false, (true, false, true)),
            (stops, None, true, (false, true, true)),
            (stops, silence(true), true, (false, true, true)),
            (stops, silence(false), false, (false, true, false)),
            (stops, silence(false), true, (false, true, false)),
            (reminds, None, true, (true, false, false)),
            (resent, None, false, (false, false, false)),
        ];
        for (alarm, silence, told, want) in table {
            let owner = Session {
                silence,
                told,
                ..session(1, Person::Owner)
            };
            let sent = targets(alarm, None, &[owner, session(2, BOB)]);
            let got = (sent[0].1.notify, sent[0].1.quiet, sent[0].1.joins);
            assert_eq!(got, want, "{alarm:?} {silence:?} {told}");
            // Pending as ever, and nothing of it is bob's.
            assert!(sent[0].1.pending);
            assert!(!sent[1].1.quiet && !sent[1].1.joins);
        }
    }
}

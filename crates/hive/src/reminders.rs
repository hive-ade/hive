//! What each person asked of the agents that wait for them (36.9): kept pending until the
//! agent's state changes, or left alone until a time and then alerted as new. The agent holds
//! its own marks while it runs (`states::Agent`); this file keeps them by session id across a
//! restart of the service (`<data>/reminders.json`), so a resumed session has them again.
//!
//! A mark is dropped with its session, when its agent goes back to work, or [`STALE_MS`] after
//! it last meant something, for a session never resumed.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hive_protocol::{AgentMark, check_login};
use serde::{Deserialize, Serialize};

use crate::json_store::{self, JsonStore};
use crate::sessions::valid_id;

/// The furthest ahead a reminder may be: 7 days.
pub const AHEAD_MS: u64 = 7 * DAY_MS;
/// How long a mark outlives its time (a kept agent's: when it was asked) with no session.
pub const STALE_MS: u64 = 30 * DAY_MS;
const DAY_MS: u64 = 24 * 3600 * 1000;
/// The most agents one person marks at once.
pub const PER_PERSON: usize = 100;
/// The most changes of their marks one teammate makes within [`CHANGES_WINDOW`], as of comments
/// (D29.10): each writes the file.
pub const CHANGES_MOST: usize = 30;
/// The sliding window of [`CHANGES_MOST`].
pub const CHANGES_WINDOW: Duration = Duration::from_secs(60);
/// The most marks of all the teammates together, so they never fill the owner's file.
pub const GUESTS_MOST: usize = 400;
/// Largest file: every mark there may be fits.
const FILE_LIMIT: u64 = 256 << 10;

/// A person: the owner (none), or a teammate on a shared service, by login. Never the owner's
/// login, so a teammate of the same name is not taken for them (29.18).
pub type Who = Option<String>;

/// What a person asked of an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Mark {
    /// Pending, looked at or not, until its state changes.
    Kept,
    /// Not pending until `at_ms` (wall clock, ms since the Unix epoch).
    Remind { at_ms: u64 },
    /// Its reminder came: pending until they look at it, as a new pending agent.
    Due,
}

/// Each person's mark of one agent.
pub type Marks = BTreeMap<Who, Mark>;

/// The mark `asked` for at `now_ms`, none to clear it; an error for a time a reminder cannot
/// have.
pub fn asked(asked: AgentMark, now_ms: u64) -> Result<Option<Mark>, String> {
    match asked {
        AgentMark::Clear => Ok(None),
        AgentMark::Keep => Ok(Some(Mark::Kept)),
        AgentMark::Remind { at_ms } if at_ms <= now_ms => {
            Err("Cannot remind you: that time has passed".to_owned())
        }
        AgentMark::Remind { at_ms } if at_ms - now_ms > AHEAD_MS => {
            Err("Cannot remind you: a reminder is at most 7 days ahead".to_owned())
        }
        AgentMark::Remind { at_ms } => Ok(Some(Mark::Remind { at_ms })),
    }
}

/// One mark in the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    session: String,
    person: Who,
    mark: Mark,
    /// When it was asked for (wall clock, ms).
    set_ms: u64,
}

impl Entry {
    /// Whether it may still matter at `now_ms`.
    fn fresh(&self, now_ms: u64) -> bool {
        let last = match self.mark {
            Mark::Remind { at_ms } => at_ms.max(self.set_ms),
            Mark::Kept | Mark::Due => self.set_ms,
        };
        now_ms < last.saturating_add(STALE_MS)
    }

    /// Whether it is one the service writes, still of use at `now_ms`.
    fn valid(&self, now_ms: u64) -> bool {
        let person = (self.person.as_ref()).is_none_or(|login| check_login(login).is_ok());
        let near = match self.mark {
            Mark::Remind { at_ms } => at_ms <= now_ms.saturating_add(AHEAD_MS),
            Mark::Kept | Mark::Due => true,
        };
        valid_id(&self.session) && person && near && self.fresh(now_ms)
    }
}

/// The file's content.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Kept {
    marks: Vec<Entry>,
}

impl Kept {
    /// Whether `person` may mark one more agent.
    fn room(&self, person: &Who) -> bool {
        let theirs = self.marks.iter().filter(|e| e.person == *person).count();
        let guests = self.marks.iter().filter(|e| e.person.is_some()).count();
        theirs < PER_PERSON && (person.is_none() || guests < GUESTS_MOST)
    }
}

/// The marks of every session, in memory and in the file.
pub struct Reminders {
    file: JsonStore<Kept>,
    /// None once the service ends ([`Reminders::end`]).
    kept: Mutex<Option<Kept>>,
    /// When each teammate changed a mark within the last [`CHANGES_WINDOW`], across their
    /// sessions and reconnects.
    changed: Mutex<HashMap<String, Vec<Instant>>>,
}

impl Reminders {
    /// The marks in `file` that are still of use at `now_ms`; none from one that cannot be used
    /// (moved aside, [`JsonStore::read`]).
    pub fn load(file: PathBuf, now_ms: u64) -> Self {
        let file = JsonStore::new(file, FILE_LIMIT);
        let read: Kept = file.read().unwrap_or_default();
        let mut kept = Kept::default();
        for entry in read.marks {
            if entry.valid(now_ms) && kept.room(&entry.person) {
                kept.marks.push(entry);
            }
        }
        Self {
            file,
            kept: Mutex::new(Some(kept)),
            changed: Mutex::default(),
        }
    }

    /// The marks of `session`.
    pub fn of(&self, session: &str) -> Marks {
        let kept = self.kept();
        let marks = kept.iter().flat_map(|kept| &kept.marks);
        marks
            .filter(|e| e.session == session)
            .map(|e| (e.person.clone(), e.mark))
            .collect()
    }

    /// Whether `person` may mark `session`: it has their mark already, or they have room.
    pub fn room(&self, session: &str, person: &Who) -> Result<(), String> {
        let marked = self.of(session).contains_key(person);
        let room = marked || self.kept().as_ref().is_none_or(|kept| kept.room(person));
        room.then_some(())
            .ok_or_else(|| "Too many agents are kept pending or have a reminder".to_owned())
    }

    /// Whether `person` may change a mark at `now`; if so, counted. A teammate changes at most
    /// [`CHANGES_MOST`] within [`CHANGES_WINDOW`]; the owner as many as they like.
    pub fn may_change(&self, person: &Who, now: Instant) -> bool {
        let Some(login) = person else { return true };
        let mut changed = self.changed.lock().unwrap_or_else(PoisonError::into_inner);
        // Bounded: only the times within the window, at most `CHANGES_MOST` a person.
        changed.retain(|_, times| {
            times.retain(|at| now.saturating_duration_since(*at) < CHANGES_WINDOW);
            !times.is_empty()
        });
        let times = changed.entry(login.clone()).or_default();
        let may = times.len() < CHANGES_MOST;
        if may {
            times.push(now);
        }
        may
    }

    /// `session` has just `marks` now, at `now_ms`; none when it ended. The file is written only
    /// when they changed; when it cannot be, the marks last as long as the service.
    pub fn keep(&self, session: &str, marks: &Marks, now_ms: u64) {
        if self.of(session) == *marks {
            return;
        }
        self.change(|kept| {
            let same = |e: &Entry| marks.get(&e.person) == Some(&e.mark);
            kept.marks.retain(|e| e.session != session || same(e));
            for (person, mark) in marks {
                let has = |e: &Entry| e.session == session && e.person == *person;
                if !kept.marks.iter().any(has) {
                    kept.marks.push(Entry {
                        session: session.to_owned(),
                        person: person.clone(),
                        mark: *mark,
                        set_ms: now_ms,
                    });
                }
            }
            kept.marks.retain(|e| e.fresh(now_ms));
        });
    }

    /// Drops the marks of the teammates `listed` refuses (no longer on the Sharing list).
    pub fn forget_people(&self, listed: &dyn Fn(&str) -> bool) {
        let gone = |e: &Entry| e.person.as_deref().is_some_and(|login| !listed(login));
        if (self.kept().iter()).any(|kept| kept.marks.iter().any(gone)) {
            self.change(|kept| kept.marks.retain(|e| !gone(e)));
        }
    }

    /// The service ends: nothing is written any more, so the sessions that end with it keep
    /// their marks for when they are resumed.
    pub fn end(&self) {
        *self.kept() = None;
    }

    fn change(&self, change: impl FnOnce(&mut Kept)) {
        let mut kept = self.kept();
        let Some(kept) = kept.as_mut() else { return };
        change(kept);
        // Off the other tasks' threads: the daemon calls it from its own.
        if let Err(err) = tokio::task::block_in_place(|| self.file.write(kept)) {
            json_store::warn(&format!("cannot keep the agents' reminders: {err}"));
        }
    }

    fn kept(&self) -> MutexGuard<'_, Option<Kept>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    const NOW: u64 = 1_800_000_000_000;
    const HOUR: u64 = 3600 * 1000;
    const DAY: u64 = 24 * HOUR;

    fn bob() -> Who {
        Some("bob".into())
    }

    fn load(dir: &Path, now_ms: u64) -> Reminders {
        Reminders::load(dir.join("reminders.json"), now_ms)
    }

    fn marks(marks: &[(Who, Mark)]) -> Marks {
        marks.iter().cloned().collect()
    }

    #[test]
    fn a_reminder_is_after_now_and_at_most_seven_days_ahead() {
        let remind = |at_ms| asked(AgentMark::Remind { at_ms }, NOW);
        let ok = |at_ms| Ok(Some(Mark::Remind { at_ms }));
        assert_eq!(remind(NOW + 1), ok(NOW + 1));
        assert_eq!(remind(NOW + 7 * DAY), ok(NOW + 7 * DAY));
        assert!(remind(NOW + 7 * DAY + 1).unwrap_err().contains("7 days"));
        assert!(remind(u64::MAX).unwrap_err().contains("7 days"));
        assert!(remind(NOW).unwrap_err().contains("passed"));
        assert!(remind(0).unwrap_err().contains("passed"));
        assert_eq!(asked(AgentMark::Keep, NOW), Ok(Some(Mark::Kept)));
        assert_eq!(asked(AgentMark::Clear, NOW), Ok(None));
    }

    #[test]
    fn a_new_service_has_each_persons_marks_of_the_sessions_that_did_not_end() {
        let tmp = tempfile::tempdir().unwrap();
        let reminders = load(tmp.path(), NOW);
        let remind = Mark::Remind { at_ms: NOW + HOUR };
        let both = marks(&[(None, remind), (bob(), Mark::Kept)]);
        reminders.keep("s1", &both, NOW);
        reminders.keep("s2", &marks(&[(None, Mark::Due)]), NOW);
        reminders.keep("s3", &marks(&[(None, Mark::Kept)]), NOW);
        // Its session ended; bob's mark of the other changed.
        reminders.keep("s3", &Marks::new(), NOW);
        let both = marks(&[(None, remind), (bob(), remind)]);
        reminders.keep("s1", &both, NOW);
        assert_eq!(reminders.of("s1"), both);
        let file = tmp.path().join("reminders.json");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        assert!(file.exists());
        // Past its time while the service was down: still there, to alert.
        let again = load(tmp.path(), NOW + 2 * HOUR);
        assert_eq!(again.of("s1"), both);
        assert_eq!(again.of("s2"), marks(&[(None, Mark::Due)]));
        assert_eq!(again.of("s3"), Marks::new());
    }

    #[test]
    fn a_service_that_ends_writes_nothing_more() {
        let tmp = tempfile::tempdir().unwrap();
        let reminders = load(tmp.path(), NOW);
        let kept = marks(&[(None, Mark::Kept)]);
        reminders.keep("s", &kept, NOW);
        reminders.end();
        // The sessions end with it.
        reminders.keep("s", &Marks::new(), NOW);
        reminders.keep("t", &kept, NOW);
        assert_eq!(reminders.room("t", &None), Ok(()));
        let again = load(tmp.path(), NOW);
        assert_eq!(again.of("s"), kept);
        assert_eq!(again.of("t"), Marks::new());
    }

    #[test]
    fn the_file_is_written_only_when_a_mark_changed() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("reminders.json");
        let reminders = load(tmp.path(), NOW);
        reminders.keep("s", &Marks::new(), NOW);
        reminders.forget_people(&|_| false);
        assert!(!file.exists());
        let kept = marks(&[(None, Mark::Kept)]);
        reminders.keep("s", &kept, NOW);
        std::fs::remove_file(&file).unwrap();
        reminders.keep("s", &kept, NOW + 1);
        // The owner is on no list.
        reminders.forget_people(&|_| false);
        assert!(!file.exists());
    }

    #[test]
    fn a_mark_of_a_session_never_resumed_goes_thirty_days_after_its_time() {
        let tmp = tempfile::tempdir().unwrap();
        let reminders = load(tmp.path(), NOW);
        let remind = marks(&[(
            None,
            Mark::Remind {
                at_ms: NOW + 2 * DAY,
            },
        )]);
        let kept = marks(&[(None, Mark::Kept)]);
        reminders.keep("r", &remind, NOW);
        reminders.keep("k", &kept, NOW);
        let left = |now| {
            let again = load(tmp.path(), now);
            (again.of("r") == remind, again.of("k") == kept)
        };
        assert_eq!(left(NOW + 30 * DAY - 1), (true, true));
        assert_eq!(left(NOW + 30 * DAY), (true, false));
        assert_eq!(left(NOW + 32 * DAY - 1), (true, false));
        assert_eq!(left(NOW + 32 * DAY), (false, false));
        // A service that runs on drops them too, on its next change.
        reminders.keep("new", &kept, NOW + 31 * DAY);
        assert_eq!(reminders.of("k"), Marks::new());
        assert_eq!(reminders.of("r"), remind);
    }

    #[test]
    fn a_person_marks_a_hundred_agents_and_the_teammates_never_fill_the_owners() {
        let tmp = tempfile::tempdir().unwrap();
        let reminders = load(tmp.path(), NOW);
        let fill = |who: &Who| {
            let one = marks(&[(who.clone(), Mark::Kept)]);
            let name = who.as_deref().unwrap_or("owner").to_owned();
            let sessions = (0..200).map(|i| format!("{name}-{i}"));
            let taken = sessions.take_while(|s| reminders.room(s, who).is_ok());
            taken.map(|s| reminders.keep(&s, &one, NOW)).count()
        };
        for person in ["a", "b", "c", "d"] {
            assert_eq!(fill(&Some(person.into())), 100, "{person}");
        }
        assert_eq!(fill(&Some("e".into())), 0);
        assert_eq!(fill(&None), 100);
        // One marked already may change.
        assert_eq!(reminders.room("owner-0", &None), Ok(()));
        let full = reminders.room("owner-100", &None).unwrap_err();
        assert!(full.contains("Too many"), "{full}");
        // All of them are read back.
        let again = load(tmp.path(), NOW);
        assert!(again.room("x", &None).is_err());
        assert_eq!(again.of("d-99").len(), 1);
    }

    #[test]
    fn a_teammate_changes_their_marks_thirty_times_a_minute_and_the_owner_as_they_like() {
        let tmp = tempfile::tempdir().unwrap();
        let reminders = load(tmp.path(), NOW);
        let at = Instant::now();
        let may = |who: &Who, secs| reminders.may_change(who, at + Duration::from_secs(secs));
        let carol: Who = Some("carol".into());
        for _ in 0..CHANGES_MOST - 1 {
            assert!(may(&bob(), 0));
        }
        assert!(may(&bob(), 30));
        assert!(!may(&bob(), 59));
        for _ in 0..=CHANGES_MOST {
            assert!(may(&None, 30));
        }
        assert!(may(&carol, 30));
        // A minute after the first ones, they leave the window; the one at 30 s stays.
        for _ in 0..CHANGES_MOST - 1 {
            assert!(may(&bob(), 60));
        }
        assert!(!may(&bob(), 89));
        assert!(may(&bob(), 90));
        // Only who changed one within the window is kept.
        assert_eq!(reminders.changed.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_teammate_off_the_list_loses_their_marks_only() {
        let tmp = tempfile::tempdir().unwrap();
        let reminders = load(tmp.path(), NOW);
        let carol: Who = Some("carol".into());
        let all = marks(&[
            (None, Mark::Kept),
            (bob(), Mark::Kept),
            (carol.clone(), Mark::Due),
        ]);
        reminders.keep("s", &all, NOW);
        reminders.forget_people(&|login| login == "bob");
        let left = marks(&[(None, Mark::Kept), (bob(), Mark::Kept)]);
        assert_eq!(reminders.of("s"), left);
        assert_eq!(load(tmp.path(), NOW).of("s"), left);
    }

    #[test]
    fn a_corrupt_file_is_moved_aside_and_an_invalid_mark_is_dropped() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("reminders.json");
        std::fs::write(&file, "{not json").unwrap();
        assert_eq!(load(tmp.path(), NOW).of("s"), Marks::new());
        let aside = tmp.path().join("reminders.json.corrupt");
        assert_eq!(std::fs::read_to_string(aside).unwrap(), "{not json");
        let entry = |session: &str, person: &str, at_ms: u64| {
            format!(
                r#"{{"session":"{session}","person":{person},"mark":{{"kind":"remind","at_ms":{at_ms}}},"set_ms":{NOW}}}"#
            )
        };
        let entries = [
            entry("../x", "null", NOW),
            entry("name", r#""Not A Login""#, NOW),
            entry("far", "null", NOW + 7 * DAY + 1),
            entry("good", r#""bob""#, NOW + 7 * DAY),
        ];
        let text = format!(r#"{{"marks":[{}]}}"#, entries.join(","));
        std::fs::write(&file, text).unwrap();
        let read = load(tmp.path(), NOW);
        for dropped in ["../x", "name", "far"] {
            assert_eq!(read.of(dropped), Marks::new(), "{dropped}");
        }
        let at_ms = NOW + 7 * DAY;
        assert_eq!(read.of("good"), marks(&[(bob(), Mark::Remind { at_ms })]));
    }

    #[test]
    fn marks_that_cannot_be_written_last_as_long_as_the_service() {
        let tmp = tempfile::tempdir().unwrap();
        // A folder in the file's place.
        std::fs::create_dir(tmp.path().join("reminders.json")).unwrap();
        let reminders = load(tmp.path(), NOW);
        json_store::warnings();
        let kept = marks(&[(None, Mark::Kept)]);
        reminders.keep("s", &kept, NOW);
        assert_eq!(reminders.of("s"), kept);
        let said = json_store::warnings();
        assert!(said[0].contains("reminders"), "{said:?}");
    }
}

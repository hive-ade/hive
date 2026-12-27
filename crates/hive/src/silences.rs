//! The spaces the service's owner silenced (36.15): their agents and terminals keep their
//! states, the bell's count and F8, and alert with an inbox item alone, for a while or until
//! they are turned on again. Kept in `<data>/silences.json`, by space id, across a restart of
//! the service; one whose time passed meanwhile is over.
//!
//! What a silence holds back is `alerts::held_back`'s; `daemon::silencing` answers the app.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use hive_protocol::Silence;

use crate::json_store::{self, JsonStore};
use crate::reminders::AHEAD_MS;

/// Largest file: a silence of every space a person makes fits.
const FILE_LIMIT: u64 = 256 << 10;

/// The silences by space id.
type Kept = BTreeMap<String, Silence>;

/// Whether `silence` lasts at `now_ms`.
fn lasts(silence: &Silence, now_ms: u64) -> bool {
    silence.until_ms.is_none_or(|until| until > now_ms)
}

/// Whether `silence` ends no later than one may, asked for at `now_ms`.
fn near(silence: &Silence, now_ms: u64) -> bool {
    (silence.until_ms).is_none_or(|until| until <= now_ms.saturating_add(AHEAD_MS))
}

/// `silence`, asked for at `now_ms`; an error for a time it cannot have.
pub fn asked(silence: Silence, now_ms: u64) -> Result<Silence, String> {
    if !lasts(&silence, now_ms) {
        Err("Cannot silence the space: that time has passed".to_owned())
    } else if !near(&silence, now_ms) {
        Err("Cannot silence the space: a time is at most 7 days ahead".to_owned())
    } else {
        Ok(silence)
    }
}

/// The silences, in memory and in the file.
pub struct Silences {
    file: JsonStore<Kept>,
    kept: Mutex<Kept>,
}

impl Silences {
    /// The silences in `file` of the spaces `exists` takes that last at `now_ms`; none from one
    /// that cannot be used (moved aside, [`JsonStore::read`]).
    pub fn load(file: PathBuf, now_ms: u64, exists: impl Fn(&str) -> bool) -> Self {
        let file = JsonStore::new(file, FILE_LIMIT);
        let mut kept: Kept = file.read().unwrap_or_default();
        kept.retain(|space, s| exists(space) && lasts(s, now_ms) && near(s, now_ms));
        Self {
            file,
            kept: Mutex::new(kept),
        }
    }

    /// Those that last at `now_ms`.
    pub fn all(&self, now_ms: u64) -> BTreeMap<String, Silence> {
        let mut kept = self.kept().clone();
        kept.retain(|_, silence| lasts(silence, now_ms));
        kept
    }

    /// Whether one ends by itself.
    pub fn timed(&self) -> bool {
        self.kept().values().any(|s| s.until_ms.is_some())
    }

    /// Silences `space`, or (none) lets it alert again: whether that changed something.
    pub fn set(&self, space: &str, silence: Option<Silence>) -> bool {
        self.change(|kept| match silence {
            Some(silence) => drop(kept.insert(space.to_owned(), silence)),
            None => drop(kept.remove(space)),
        })
    }

    /// Drops those over at `now_ms`: whether there were some.
    pub fn end(&self, now_ms: u64) -> bool {
        self.change(|kept| kept.retain(|_, silence| lasts(silence, now_ms)))
    }

    /// Drops those of the spaces `exists` refuses, whose ids another space may get: whether
    /// there were some.
    pub fn forget(&self, exists: impl Fn(&str) -> bool) -> bool {
        self.change(|kept| kept.retain(|space, _| exists(space)))
    }

    /// Applies `change`, and writes the file when it changed something; when it cannot be, the
    /// silences last as long as the service.
    fn change(&self, change: impl FnOnce(&mut Kept)) -> bool {
        let mut kept = self.kept();
        let before = kept.clone();
        change(&mut kept);
        if *kept == before {
            return false;
        }
        // Off the other tasks' threads: the daemon calls it from its own.
        if let Err(err) = tokio::task::block_in_place(|| self.file.write(&kept)) {
            json_store::warn(&format!("cannot keep the silenced spaces: {err}"));
        }
        true
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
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

    fn until(until_ms: impl Into<Option<u64>>) -> Silence {
        Silence {
            until_ms: until_ms.into(),
            except_actions: true,
        }
    }

    fn load(dir: &Path, now_ms: u64) -> Silences {
        Silences::load(dir.join("silences.json"), now_ms, |_| true)
    }

    fn names(silences: &Silences, now_ms: u64) -> Vec<String> {
        silences.all(now_ms).into_keys().collect()
    }

    #[test]
    fn a_silence_ends_after_now_and_at_most_seven_days_ahead_or_never() {
        for ok in [until(None), until(NOW + 1), until(NOW + 7 * DAY)] {
            assert_eq!(asked(ok, NOW), Ok(ok));
        }
        for past in [NOW, 0] {
            assert!(asked(until(past), NOW).unwrap_err().contains("passed"));
        }
        for far in [NOW + 7 * DAY + 1, u64::MAX] {
            assert!(asked(until(far), NOW).unwrap_err().contains("7 days"));
        }
    }

    #[test]
    fn a_new_service_has_the_silences_whose_time_has_not_passed() {
        let tmp = tempfile::tempdir().unwrap();
        let silences = load(tmp.path(), NOW);
        let calls = Silence {
            until_ms: Some(NOW + HOUR),
            except_actions: false,
        };
        assert!(silences.set("hour", Some(calls)));
        assert!(silences.set("day", Some(until(NOW + DAY))));
        assert!(silences.set("on", Some(until(None))));
        let file = tmp.path().join("silences.json");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        assert!(file.exists());
        let again = load(tmp.path(), NOW + HOUR - 1);
        assert_eq!(again.all(NOW + HOUR - 1), silences.all(NOW));
        assert_eq!(again.all(NOW)["hour"], calls);
        // Over while the service was down.
        let late = load(tmp.path(), NOW + HOUR);
        assert_eq!(names(&late, NOW), ["day", "on"]);
        // One further ahead than any may be asked for (the clock went back) is not kept.
        assert_eq!(names(&load(tmp.path(), NOW - 7 * DAY), 0), ["on"]);
        // A space that is no longer there.
        let gone = Silences::load(file.clone(), NOW, |space| space != "on");
        assert_eq!(names(&gone, NOW), ["day", "hour"]);
        std::fs::write(&file, "{").unwrap();
        assert!(names(&load(tmp.path(), NOW), NOW).is_empty());
        assert!(tmp.path().join("silences.json.corrupt").exists());
    }

    #[test]
    fn a_silence_is_over_at_its_time_and_dropped_then() {
        let tmp = tempfile::tempdir().unwrap();
        let silences = load(tmp.path(), NOW);
        silences.set("a", Some(until(None)));
        assert!(!silences.timed());
        silences.set("b", Some(until(NOW + HOUR)));
        assert!(silences.timed());
        assert_eq!(names(&silences, NOW + HOUR - 1), ["a", "b"]);
        assert!(!silences.end(NOW + HOUR - 1));
        assert_eq!(names(&silences, NOW + HOUR), ["a"]);
        assert!(silences.end(NOW + HOUR));
        assert!(!silences.timed());
        assert_eq!(names(&load(tmp.path(), NOW), NOW), ["a"]);
    }

    #[test]
    fn a_change_says_whether_it_changed_and_writes_only_then() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("silences.json");
        let silences = load(tmp.path(), NOW);
        assert!(!silences.set("a", None));
        assert!(!file.exists());
        assert!(silences.set("a", Some(until(None))));
        std::fs::remove_file(&file).unwrap();
        assert!(!silences.set("a", Some(until(None))));
        assert!(!silences.forget(|space| space == "a"));
        assert!(!file.exists());
        assert!(silences.forget(|space| space == "b"));
        assert!(names(&silences, NOW).is_empty());
        assert!(file.exists());
        silences.set("a", Some(until(None)));
        assert!(silences.set("a", None));
        assert!(names(&load(tmp.path(), NOW), NOW).is_empty());
    }

    #[test]
    fn a_silence_that_cannot_be_written_lasts_as_long_as_the_service() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("data"), "").unwrap();
        let file = tmp.path().join("data/silences.json");
        let silences = Silences::load(file, NOW, |_| true);
        assert!(silences.set("a", Some(until(None))));
        assert_eq!(names(&silences, NOW), ["a"]);
    }
}

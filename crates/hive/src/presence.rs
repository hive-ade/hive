//! Presence of a shared service (29.15, `docs/spike/multiplayer.md` §6), the parts that hold
//! no session: how often `presence` goes out and `view` comes in, the grace a dropped app gets
//! before its person leaves, the avatar colour of a login and the form of a [`ViewTab`]. Every
//! function takes the time it is called at, so tests drive a fake clock.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use hive_protocol::multiplayer::{COLORS, VIEW_PATH_LIMIT, ViewTab};

/// The shortest gap between two `presence` messages to one session: at most 4 a second.
pub const GAP: Duration = Duration::from_millis(250);
/// The most `view`s taken from one session in any second; past it they are dropped, silently.
pub const VIEWS_PER_SECOND: usize = 20;
/// How long a dropped app's person shows as "reconnecting" before leaving.
pub const GRACE: Duration = Duration::from_secs(30);
/// The most dropped apps waiting at once; past it, the one that left first goes.
pub const GRACE_MOST: usize = 64;
/// The most dropped apps of one person waiting at once (an `app_id` is the app's to pick);
/// past it, their app that left first goes.
pub const PERSON_GRACE_MOST: usize = 4;

const SECOND: Duration = Duration::from_secs(1);

/// What goes out to a session, at most one per [`GAP`]: the latest value offered is kept, and
/// the last one is always sent.
#[derive(Debug)]
pub struct Throttle<T> {
    sent: Option<Instant>,
    kept: Option<T>,
}

impl<T> Default for Throttle<T> {
    fn default() -> Self {
        Self {
            sent: None,
            kept: None,
        }
    }
}

impl<T> Throttle<T> {
    /// `value`, the latest: to send now when the last one went at least [`GAP`] ago, else kept
    /// (in place of any kept before) until [`Throttle::due`].
    pub fn offer(&mut self, value: T, now: Instant) -> Option<T> {
        if self.sent.is_some_and(|sent| now < sent + GAP) {
            self.kept = Some(value);
            return None;
        }
        self.kept = None;
        self.sent = Some(now);
        Some(value)
    }

    /// When the kept value is to be sent; `None` with nothing kept.
    pub fn due(&self) -> Option<Instant> {
        self.kept.as_ref()?;
        self.sent.map(|sent| sent + GAP)
    }

    /// The kept value once it is [`Throttle::due`] at `now`.
    pub fn poll(&mut self, now: Instant) -> Option<T> {
        if self.due().is_some_and(|due| now >= due) {
            self.sent = Some(now);
            return self.kept.take();
        }
        None
    }
}

/// What comes in from a session: at most [`VIEWS_PER_SECOND`] `view`s in any second.
#[derive(Debug, Default)]
pub struct Views {
    taken: VecDeque<Instant>,
}

impl Views {
    /// Whether a `view` arriving at `now` is taken; one past the rate is dropped.
    pub fn take(&mut self, now: Instant) -> bool {
        while self
            .taken
            .front()
            .is_some_and(|&first| now >= first + SECOND)
        {
            self.taken.pop_front();
        }
        if self.taken.len() >= VIEWS_PER_SECOND {
            return false;
        }
        self.taken.push_back(now);
        true
    }
}

/// The apps that dropped and may come back, by person and `app_id`, each for [`GRACE`].
#[derive(Debug, Default)]
pub struct Grace {
    left: BTreeMap<(String, String), Instant>,
}

impl Grace {
    /// `person`'s app `app` dropped at `now`.
    pub fn left(&mut self, person: &str, app: &str, now: Instant) {
        let key = (person.to_owned(), app.to_owned());
        if !self.left.contains_key(&key) {
            let theirs = self.left.keys().filter(|(who, _)| who == person).count();
            if theirs >= PERSON_GRACE_MOST {
                self.drop_first(|who| who == person);
            } else if self.left.len() >= GRACE_MOST {
                self.drop_first(|_| true);
            }
        }
        self.left.insert(key, now);
    }

    /// Forgets the app that left first among those of the people `whose` says.
    fn drop_first(&mut self, whose: impl Fn(&str) -> bool) {
        let first = self
            .left
            .iter()
            .filter(|((who, _), _)| whose(who))
            .min_by_key(|(_, at)| **at);
        if let Some(key) = first.map(|(key, _)| key.clone()) {
            self.left.remove(&key);
        }
    }

    /// `person`'s app `app` connected again: whether it was still within its grace.
    pub fn back(&mut self, person: &str, app: &str, now: Instant) -> bool {
        let key = (person.to_owned(), app.to_owned());
        self.left.remove(&key).is_some_and(|at| now < at + GRACE)
    }

    /// Whether `person` shows as "reconnecting" at `now`: an app of theirs dropped within its
    /// grace, and no other app of theirs is `connected`.
    pub fn reconnecting(&self, person: &str, connected: bool, now: Instant) -> bool {
        !connected
            && self
                .left
                .iter()
                .any(|((who, _), &at)| who == person && now < at + GRACE)
    }

    /// The apps whose grace is over at `now`, forgotten: their person leaves unless another app
    /// of theirs is connected.
    pub fn expire(&mut self, now: Instant) -> Vec<(String, String)> {
        let over: Vec<(String, String)> = self
            .left
            .iter()
            .filter(|(_, at)| now >= **at + GRACE)
            .map(|(key, _)| key.clone())
            .collect();
        for key in &over {
            self.left.remove(key);
        }
        over
    }
}

/// The avatar colour of `login`, `0..`[`COLORS`]: FNV-1a of its bytes, the same on every host
/// and version.
pub fn color(login: &str) -> u8 {
    let hash = login.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    (hash % u32::from(COLORS)) as u8
}

/// Whether `tab` names a path the service passes on: relative to the worktree, with no `..`,
/// at most [`VIEW_PATH_LIMIT`] bytes, with no control or bidirectional-override characters.
/// Whether it exists is never checked.
pub fn check_tab(tab: &ViewTab) -> Result<(), String> {
    let path = match tab {
        ViewTab::Terminal => return Ok(()),
        ViewTab::File { path } | ViewTab::Diff { path } => path,
    };
    if path.is_empty() {
        return Err("a tab's path is empty".to_owned());
    }
    if path.len() > VIEW_PATH_LIMIT {
        return Err(format!("a tab's path is at most {VIEW_PATH_LIMIT} bytes"));
    }
    if path.chars().any(|c| c.is_control() || is_bidi(c)) {
        return Err("a tab's path holds a control character".to_owned());
    }
    let bytes = path.as_bytes();
    let drive = bytes.first().is_some_and(u8::is_ascii_alphabetic) && bytes.get(1) == Some(&b':');
    if path.starts_with(['/', '\\']) || drive {
        return Err("a tab's path is relative to its worktree".to_owned());
    }
    if path.split(['/', '\\']).any(|part| part == "..") {
        return Err("a tab's path never goes up (`..`)".to_owned());
    }
    Ok(())
}

/// The characters that reorder text as shown: the bidirectional embeddings, overrides and
/// isolates (U+202A–202E, U+2066–2069).
fn is_bidi(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn presence_goes_out_at_most_every_gap_and_the_last_always_goes() {
        let t0 = Instant::now();
        let mut out = Throttle::default();
        assert_eq!(out.due(), None);
        assert_eq!(out.poll(t0), None);
        assert_eq!(out.offer(1, t0), Some(1));
        // Within the gap: kept, the latest only.
        assert_eq!(out.offer(2, t0 + ms(10)), None);
        assert_eq!(out.offer(3, t0 + ms(249)), None);
        assert_eq!(out.due(), Some(t0 + GAP));
        assert_eq!(out.poll(t0 + ms(249)), None);
        assert_eq!(out.poll(t0 + GAP), Some(3));
        assert_eq!(out.due(), None);
        assert_eq!(out.poll(t0 + ms(900)), None);
        // The gap counts from that send.
        assert_eq!(out.offer(4, t0 + ms(400)), None);
        assert_eq!(out.due(), Some(t0 + GAP + GAP));
        // Past the gap a new one goes at once, and replaces the kept one.
        assert_eq!(out.offer(5, t0 + GAP + GAP), Some(5));
        assert_eq!(out.due(), None);
        assert_eq!(out.poll(t0 + ms(2000)), None);
    }

    #[test]
    fn a_steady_flood_goes_out_at_four_a_second_ending_with_the_last() {
        let t0 = Instant::now();
        let mut out = Throttle::default();
        let mut sent = Vec::new();
        // One offer every 10 ms for two seconds, polled as often.
        for i in 0..200u64 {
            let now = t0 + ms(i * 10);
            sent.extend(out.poll(now).map(|v| (now, v)));
            sent.extend(out.offer(i, now).map(|v| (now, v)));
        }
        let end = t0 + ms(2000);
        sent.extend(out.poll(end).map(|v| (end, v)));
        assert_eq!(sent.last().map(|(_, v)| *v), Some(199));
        assert!(sent.windows(2).all(|w| w[1].0 - w[0].0 >= GAP), "{sent:?}");
        assert_eq!(sent.len(), 9);
    }

    #[test]
    fn views_past_twenty_in_a_second_are_dropped() {
        let t0 = Instant::now();
        let mut views = Views::default();
        let taken = (0..30).filter(|&i| views.take(t0 + ms(i))).count();
        assert_eq!(taken, VIEWS_PER_SECOND);
        // The window slides: a second after the first, room for one again.
        assert!(!views.take(t0 + ms(999)));
        assert!(views.take(t0 + ms(1000)));
        assert!(!views.take(t0 + ms(1000)));
        assert!(views.take(t0 + ms(1019)));
        // Long after, all of them again.
        let later = t0 + ms(5000);
        assert_eq!((0..25).filter(|_| views.take(later)).count(), 20);
    }

    #[test]
    fn a_dropped_app_reconnects_within_its_grace() {
        let t0 = Instant::now();
        let mut grace = Grace::default();
        assert!(!grace.reconnecting("bob", false, t0));
        grace.left("bob", "laptop", t0);
        assert!(grace.reconnecting("bob", false, t0 + ms(29_999)));
        // Not while another app of bob's is connected; never someone else.
        assert!(!grace.reconnecting("bob", true, t0));
        assert!(!grace.reconnecting("carol", false, t0));
        assert!(!grace.reconnecting("bob", false, t0 + GRACE));
        assert_eq!(
            grace.expire(t0 + ms(29_999)),
            Vec::<(String, String)>::new()
        );
        // Back with the same app: taken over; another app is a new one.
        assert!(!grace.back("bob", "desktop", t0 + ms(10)));
        assert!(grace.back("bob", "laptop", t0 + ms(29_999)));
        assert!(!grace.back("bob", "laptop", t0 + ms(29_999)));
        assert!(!grace.reconnecting("bob", false, t0));
        // Back too late: a new session.
        grace.left("bob", "laptop", t0);
        assert!(!grace.back("bob", "laptop", t0 + GRACE));
    }

    #[test]
    fn a_grace_over_forgets_the_app() {
        let t0 = Instant::now();
        let mut grace = Grace::default();
        grace.left("bob", "a", t0);
        grace.left("bob", "b", t0 + ms(5));
        grace.left("carol", "a", t0 + GRACE);
        let key = |p: &str, a: &str| (p.to_owned(), a.to_owned());
        assert_eq!(grace.expire(t0 + GRACE), [key("bob", "a")]);
        assert!(grace.reconnecting("bob", false, t0 + GRACE));
        assert_eq!(
            grace.expire(t0 + GRACE + GRACE),
            [key("bob", "b"), key("carol", "a")]
        );
        assert!(!grace.back("bob", "b", t0));
    }

    #[test]
    fn at_most_so_many_apps_wait() {
        let t0 = Instant::now();
        let mut grace = Grace::default();
        let who = |i: u64| format!("p{i:03}");
        for i in 0..GRACE_MOST as u64 + 2 {
            grace.left(&who(i), "app", t0 + ms(i));
        }
        assert_eq!(grace.left.len(), GRACE_MOST);
        // The two that left first went.
        assert!(!grace.back(&who(0), "app", t0));
        assert!(!grace.back(&who(1), "app", t0));
        assert!(grace.back(&who(2), "app", t0));
        // The same app leaving again is one entry, at its new time, and pushes none out.
        grace.left(&who(2), "app", t0 + ms(400));
        grace.left(&who(3), "app", t0 + ms(500));
        assert_eq!(grace.left.len(), GRACE_MOST);
        assert!(grace.back(&who(3), "app", t0 + ms(500) + GRACE - ms(1)));
        assert!(grace.back(&who(4), "app", t0));
    }

    #[test]
    fn one_person_s_fresh_apps_push_out_only_their_own() {
        let t0 = Instant::now();
        let mut grace = Grace::default();
        grace.left("carol", "laptop", t0);
        for i in 0..10u64 {
            grace.left("bob", &format!("app{i}"), t0 + ms(i + 1));
        }
        assert_eq!(grace.left.len(), PERSON_GRACE_MOST + 1);
        assert!(grace.back("carol", "laptop", t0));
        // Bob's last four wait; again with one of them, nothing goes.
        grace.left("bob", "app9", t0 + ms(20));
        assert_eq!(grace.left.len(), PERSON_GRACE_MOST);
        for i in 0..6 {
            assert!(!grace.back("bob", &format!("app{i}"), t0), "{i}");
        }
        for i in 6..10 {
            assert!(grace.back("bob", &format!("app{i}"), t0), "{i}");
        }
    }

    #[test]
    fn a_login_s_colour_is_stable_and_spread() {
        // FNV-1a 32: "" is the offset basis, "a" 0xe40c292c.
        assert_eq!(color(""), (0x811c_9dc5_u32 % 8) as u8);
        assert_eq!(color("a"), (0xe40c_292c_u32 % 8) as u8);
        assert_eq!(color("bob"), color("bob"));
        let mut used = [0usize; COLORS as usize];
        for i in 0..800 {
            used[usize::from(color(&format!("user{i}")))] += 1;
        }
        assert!(used.iter().all(|&n| (50..150).contains(&n)), "{used:?}");
    }

    #[test]
    fn a_tab_s_path_is_relative_short_and_plain() {
        let file = |path: &str| ViewTab::File { path: path.into() };
        let diff = |path: &str| ViewTab::Diff { path: path.into() };
        assert_eq!(check_tab(&ViewTab::Terminal), Ok(()));
        let long = "a/".repeat(VIEW_PATH_LIMIT / 2 - 1) + "bc";
        assert_eq!(long.len(), VIEW_PATH_LIMIT);
        for good in [
            "a.rs",
            "src/a.rs",
            ".hidden/..x",
            "a..b",
            "ab:c",
            "1:x",
            "./a",
            &long,
        ] {
            assert_eq!(check_tab(&file(good)), Ok(()), "{good:?}");
            assert_eq!(check_tab(&diff(good)), Ok(()), "{good:?}");
        }
        let refused = [
            ("", "a tab's path is empty"),
            (&(long.clone() + "d"), "a tab's path is at most 1024 bytes"),
            ("a\nb", "a tab's path holds a control character"),
            ("a\u{202e}b", "a tab's path holds a control character"),
            ("a\u{2066}", "a tab's path holds a control character"),
            ("/etc/passwd", "a tab's path is relative to its worktree"),
            ("\\x", "a tab's path is relative to its worktree"),
            ("C:x", "a tab's path is relative to its worktree"),
            ("..", "a tab's path never goes up (`..`)"),
            ("a/../../b", "a tab's path never goes up (`..`)"),
            ("a\\..\\b", "a tab's path never goes up (`..`)"),
            ("a/..", "a tab's path never goes up (`..`)"),
        ];
        for (bad, why) in refused {
            assert_eq!(check_tab(&file(bad)), Err(why.to_owned()), "{bad:?}");
            assert_eq!(check_tab(&diff(bad)), Err(why.to_owned()), "{bad:?}");
        }
        // Just outside the bidirectional ranges: plain.
        for c in ['\u{2029}', '\u{202f}', '\u{2065}', '\u{206a}'] {
            assert!(!is_bidi(c), "{c:?}");
        }
    }
}

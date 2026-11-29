//! Presence of a shared service (29.15, `docs/spike/multiplayer.md` §6): how often `presence`
//! goes out and `view` comes in, the grace a dropped app gets before its person leaves, the
//! avatar colour of a login, the form of a [`ViewTab`], and the [`Room`]: where each connected
//! app is, from its `view`, and what each one is sent. Every function takes the time it is
//! called at, so tests drive a fake clock; the daemon gives it the sessions (`daemon::presence`).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::{Duration, Instant};

use hive_protocol::multiplayer::{COLORS, Following, PresencePerson, VIEW_PATH_LIMIT, ViewTab};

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
            .min_by_key(|(_, at)| **at)
            .map(|(key, _)| key.clone());
        self.left.retain(|key, _| Some(key) != first.as_ref());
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

    /// The apps still within their grace at `now`, by person and `app_id`, in that order.
    pub fn waiting(&self, now: Instant) -> impl Iterator<Item = (&str, &str)> {
        (self.left.iter())
            .filter(move |(_, at)| now < **at + GRACE)
            .map(|((who, app), _)| (who.as_str(), app.as_str()))
    }

    /// When the first grace waiting ends; `None` with none.
    pub fn next(&self) -> Option<Instant> {
        self.left.values().min().map(|at| *at + GRACE)
    }
}

/// How long a window without the focus takes to show as away.
pub const AWAY: Duration = Duration::from_secs(5 * 60);

/// Where an app is, from its last `view`: the worktree shown, its tab and the first line in
/// view.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Place {
    pub worktree: Option<String>,
    pub tab: Option<ViewTab>,
    pub line: Option<u32>,
}

/// A connected app, as presence names it: its session's id, its person's login and display
/// name, and its `app_id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Member<'a> {
    pub id: u64,
    pub name: &'a str,
    pub display: &'a str,
    pub app: &'a str,
}

/// How an app left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Left {
    /// Its link dropped (no `bye`): it shows as reconnecting for its [`GRACE`], still
    /// followed.
    Dropped,
    /// It said `bye`: gone at once, and nobody follows it any more.
    Bye,
    /// A new connection of the same app took over: that one is it now.
    Replaced,
}

/// What presence holds of one connected app.
#[derive(Debug)]
struct App {
    /// Its person's login and its `app_id`.
    who: (String, String),
    /// Its last `view`'s place, and whether a shared space holds its worktree (only then is
    /// it named).
    place: Place,
    shown: bool,
    focused: bool,
    /// When `focused` last changed (or it joined, unfocused).
    since: Instant,
    views: Views,
    /// What it is sent, and the last list offered to it (none yet: its first goes out, even
    /// an empty one).
    out: Throttle<Vec<PresencePerson>>,
    wanted: Option<Vec<PresencePerson>>,
    following: Option<Following>,
}

/// Where every connected app is, the dropped ones within their grace, and what each app was
/// sent: [`Room::due`] says what goes out.
#[derive(Debug, Default)]
pub struct Room {
    apps: HashMap<u64, App>,
    grace: Grace,
    /// The display names of the apps within their grace, by person and `app_id`.
    displays: BTreeMap<(String, String), String>,
}

impl Room {
    /// `member` connected at `now`: nowhere yet, without the focus; back within its grace, it
    /// no longer shows as reconnecting (its display name goes at the next [`Room::due`]).
    pub fn join(&mut self, member: Member<'_>, now: Instant) {
        self.grace.back(member.name, member.app, now);
        let app = App {
            who: (member.name.to_owned(), member.app.to_owned()),
            place: Place::default(),
            shown: false,
            focused: false,
            since: now,
            views: Views::default(),
            out: Throttle::default(),
            wanted: None,
            following: None,
        };
        self.apps.insert(member.id, app);
    }

    /// Whether a `view` of the app `id` arriving at `now` is taken ([`Views`]): one past the
    /// rate, or of an app not joined, is dropped.
    pub fn take(&mut self, id: u64, now: Instant) -> bool {
        self.apps
            .get_mut(&id)
            .is_some_and(|app| app.views.take(now))
    }

    /// The app `id`'s `view` at `now`: its `place` (named only when `shown`: a shared space
    /// holds it), focus and whom it follows (checked by the caller).
    pub fn view(
        &mut self,
        id: u64,
        (place, shown): (Place, bool),
        focused: bool,
        following: Option<Following>,
        now: Instant,
    ) {
        if let Some(app) = self.apps.get_mut(&id) {
            if app.focused != focused {
                app.since = now;
            }
            app.place = place;
            app.shown = shown;
            app.focused = focused;
            app.following = following;
        }
    }

    /// Whether each app's worktree is still in a shared space (the Sharing list or the spaces
    /// changed), as `shown` says.
    pub fn reshow(&mut self, shown: impl Fn(&str) -> bool) {
        for app in self.apps.values_mut() {
            app.shown = app.place.worktree.as_deref().is_some_and(&shown);
        }
    }

    /// `member` left at `now`, as `left` says.
    pub fn leave(&mut self, member: Member<'_>, left: Left, now: Instant) {
        if self.apps.remove(&member.id).is_none() {
            return;
        }
        match left {
            Left::Dropped => {
                self.grace.left(member.name, member.app, now);
                let key = (member.name.to_owned(), member.app.to_owned());
                self.displays.insert(key, member.display.to_owned());
            }
            Left::Bye => self.unfollow(member.name, member.app),
            // Closed (a takeover, or the Sharing list): followed still only while that app is
            // here again.
            Left::Replaced => {
                let key = (member.name.to_owned(), member.app.to_owned());
                if !self.apps.values().any(|app| app.who == key) {
                    self.unfollow(member.name, member.app);
                }
            }
        }
    }

    /// Nobody follows `name`'s app `app` any more.
    fn unfollow(&mut self, name: &str, app: &str) {
        for each in self.apps.values_mut() {
            if (each.following.as_ref()).is_some_and(|f| f.name == name && f.app == app) {
                each.following = None;
            }
        }
    }

    /// Whom the app `id` follows (29.16 alerts them too).
    pub fn following(&self, id: u64) -> Option<&Following> {
        self.apps.get(&id)?.following.as_ref()
    }

    /// Everyone presence names at `now`: each of `members` (by its session's id), then each
    /// dropped app within its grace of a person with no app connected.
    fn people(&self, members: &[Member<'_>], now: Instant) -> Vec<(Option<u64>, PresencePerson)> {
        let connected = members.iter().filter_map(|member| {
            let app = self.apps.get(&member.id)?;
            let (place, shown) = (&app.place, app.shown);
            let person = PresencePerson {
                name: member.name.to_owned(),
                display: member.display.to_owned(),
                app: member.app.to_owned(),
                color: color(member.name),
                worktree: place.worktree.clone().filter(|_| shown),
                tab: place.tab.clone().filter(|_| shown),
                line: place.line.filter(|_| shown),
                focused: app.focused,
                away: !app.focused && now >= app.since + AWAY,
                reconnecting: false,
            };
            Some((Some(member.id), person))
        });
        // Connected: joined, and not left yet.
        let here =
            |name: &str| (members.iter()).any(|m| m.name == name && self.apps.contains_key(&m.id));
        let waiting = (self.grace.waiting(now)).filter(|(name, _)| !here(name));
        let dropped = waiting.map(|(name, app)| {
            let key = (name.to_owned(), app.to_owned());
            let display = self.displays.get(&key).map_or(name, String::as_str);
            let person = PresencePerson {
                name: name.to_owned(),
                display: display.to_owned(),
                app: app.to_owned(),
                color: color(name),
                worktree: None,
                tab: None,
                line: None,
                focused: false,
                away: false,
                reconnecting: true,
            };
            (None, person)
        });
        connected.chain(dropped).collect()
    }

    /// What goes out at `now` to each of `members` (the apps connected): everyone else
    /// presence names, when that changed since it was last offered and its [`Throttle`] lets
    /// it, or the one its throttle kept, once due. With sharing off (`on` false), an empty list
    /// once. The graces over are forgotten first, and the apps no longer among `members` (a
    /// session taken over or closed, before it says it left) leave as closed.
    pub fn due(
        &mut self,
        members: &[Member<'_>],
        on: bool,
        now: Instant,
    ) -> Vec<(u64, Vec<PresencePerson>)> {
        let gone: Vec<(u64, (String, String))> = (self.apps.iter())
            .filter(|(id, _)| !members.iter().any(|m| m.id == **id))
            .map(|(id, app)| (*id, app.who.clone()))
            .collect();
        for (id, (name, app)) in gone {
            let member = Member {
                id,
                name: &name,
                display: &name,
                app: &app,
            };
            self.leave(member, Left::Replaced, now);
        }
        for (name, app) in self.grace.expire(now) {
            self.unfollow(&name, &app);
        }
        // The display names of the apps no longer waiting: over, back, or pushed out by a cap.
        let waiting: Vec<(String, String)> = (self.grace.waiting(now))
            .map(|(name, app)| (name.to_owned(), app.to_owned()))
            .collect();
        self.displays.retain(|key, _| waiting.contains(key));
        let everyone = if on {
            self.people(members, now)
        } else {
            Vec::new()
        };
        let mut out = Vec::new();
        for member in members {
            let Some(app) = self.apps.get_mut(&member.id) else {
                continue;
            };
            // Nothing at all to an app while the service is not shared, until it was sent one.
            if !on && app.wanted.is_none() {
                continue;
            }
            let others = everyone.iter().filter(|(id, _)| *id != Some(member.id));
            let list: Vec<PresencePerson> = others.map(|(_, person)| person.clone()).collect();
            let sent = if app.wanted.as_ref() == Some(&list) {
                app.out.poll(now)
            } else {
                app.wanted = Some(list.clone());
                app.out.offer(list, now)
            };
            out.extend(sent.map(|list| (member.id, list)));
        }
        out
    }

    /// When [`Room::due`] has something to send next with nothing else changing: a list kept
    /// by a throttle, a window becoming away, a grace ending.
    pub fn next(&self, now: Instant) -> Option<Instant> {
        let kept = self.apps.values().filter_map(|app| app.out.due());
        let away = (self.apps.values())
            .filter(|app| !app.focused && now < app.since + AWAY)
            .map(|app| app.since + AWAY);
        kept.chain(away).chain(self.grace.next()).min()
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
        ViewTab::Terminal { .. } => return Ok(()),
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
        assert_eq!(check_tab(&ViewTab::Terminal { id: None }), Ok(()));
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

    const ALICE: Member<'static> = Member {
        id: 1,
        name: "alice",
        display: "alice",
        app: "mac",
    };
    const BOB: Member<'static> = Member {
        id: 2,
        name: "bob",
        display: "Bob",
        app: "laptop",
    };

    fn at(worktree: &str, path: &str, line: u32) -> Place {
        Place {
            worktree: Some(worktree.into()),
            tab: Some(ViewTab::File { path: path.into() }),
            line: Some(line),
        }
    }

    fn follows(member: Member<'_>) -> Option<Following> {
        Some(Following {
            name: member.name.into(),
            app: member.app.into(),
        })
    }

    /// What each app is sent at `now`, by its session's id.
    fn sent(room: &mut Room, members: &[Member<'_>], now: Instant) -> Vec<(u64, Vec<String>)> {
        let shown = |p: &PresencePerson| {
            let tab = match &p.tab {
                Some(ViewTab::File { path }) => path.clone(),
                Some(ViewTab::Diff { path }) => format!("diff {path}"),
                Some(ViewTab::Terminal { .. }) => "terminal".into(),
                None => "-".into(),
            };
            let state = match (p.reconnecting, p.away, p.focused) {
                (true, ..) => "reconnecting",
                (_, true, _) => "away",
                (_, _, true) => "focused",
                _ => "unfocused",
            };
            let line = p.line.map_or("-".into(), |l| l.to_string());
            let place = p.worktree.as_deref().unwrap_or("-");
            format!("{} {} {place} {tab} {line} {state}", p.display, p.app)
        };
        (room.due(members, true, now).into_iter())
            .map(|(id, people)| (id, people.iter().map(shown).collect()))
            .collect()
    }

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn each_app_is_sent_where_the_others_are_at_most_four_times_a_second() {
        let start = Instant::now();
        let t0 = start + GAP;
        let mut room = Room::default();
        let both = [ALICE, BOB];
        // Not shared: a new app is sent nothing at all.
        room.join(ALICE, start);
        assert_eq!(room.due(&[ALICE], false, start), []);
        // Shared, bob not joined yet: nothing of him, nothing to him; alice alone is sent her
        // first list, empty (a reconnected app forgets who it saw before).
        assert_eq!(sent(&mut room, &both, start), [(1, vec![])]);
        assert_eq!(sent(&mut room, &both, start), []);
        room.join(BOB, t0);
        assert_eq!(
            sent(&mut room, &both, t0),
            [
                (1, list(&["Bob laptop - - - unfocused"])),
                (2, list(&["alice mac - - - unfocused"]))
            ]
        );
        // Nothing changed: nothing sent.
        assert_eq!(sent(&mut room, &both, t0 + ms(1)), []);
        room.view(2, (at("/r", "a.rs", 4), true), true, None, t0 + ms(10));
        // Within the gap: kept for alice, sent once due, the latest only.
        assert_eq!(sent(&mut room, &both, t0 + ms(10)), []);
        assert_eq!(room.next(t0 + ms(10)), Some(t0 + GAP));
        room.view(2, (at("/r", "a.rs", 9), true), true, None, t0 + ms(20));
        assert_eq!(sent(&mut room, &both, t0 + ms(20)), []);
        assert_eq!(
            sent(&mut room, &both, t0 + GAP),
            [(1, list(&["Bob laptop /r a.rs 9 focused"]))]
        );
        assert_eq!(sent(&mut room, &both, t0 + ms(600)), []);
        // A tab and line outside the shared spaces are never named.
        room.view(
            2,
            (at("/private", "b.rs", 1), false),
            true,
            None,
            t0 + ms(700),
        );
        assert_eq!(
            sent(&mut room, &both, t0 + ms(700)),
            [(1, list(&["Bob laptop - - - focused"]))]
        );
        // Shared since: named, as the Sharing list now says.
        room.reshow(|worktree| worktree == "/private");
        assert_eq!(
            sent(&mut room, &both, t0 + ms(1000)),
            [(1, list(&["Bob laptop /private b.rs 1 focused"]))]
        );
        room.reshow(|_| false);
        let diff = Place {
            tab: Some(ViewTab::Diff {
                path: "c.rs".into(),
            }),
            ..at("/r", "", 2)
        };
        room.view(2, (diff, true), true, None, t0 + ms(1300));
        assert_eq!(
            sent(&mut room, &both, t0 + ms(1300)),
            [(1, list(&["Bob laptop /r diff c.rs 2 focused"]))]
        );
        let terminal = Place {
            worktree: Some("/r".into()),
            tab: Some(ViewTab::Terminal { id: None }),
            line: None,
        };
        room.view(2, (terminal, true), true, None, t0 + ms(1600));
        assert_eq!(
            sent(&mut room, &both, t0 + ms(1600)),
            [(1, list(&["Bob laptop /r terminal - focused"]))]
        );
        // Sharing off: an empty list, once.
        assert_eq!(
            room.due(&both, false, t0 + ms(2000)),
            [(1, vec![]), (2, vec![])]
        );
        assert_eq!(room.due(&both, false, t0 + ms(3000)), []);
        // An app not joined sends no view.
        assert!(!room.take(9, t0));
        room.view(9, (Place::default(), false), true, None, t0);
        assert_eq!(room.following(9), None);
    }

    #[test]
    fn a_window_without_the_focus_for_five_minutes_is_away() {
        assert_eq!(AWAY, Duration::from_secs(300));
        let t0 = Instant::now();
        let mut room = Room::default();
        let both = [ALICE, BOB];
        room.join(ALICE, t0);
        room.join(BOB, t0);
        room.view(1, (Place::default(), false), true, None, t0);
        room.view(2, (Place::default(), false), true, None, t0);
        sent(&mut room, &both, t0);
        // Nothing to wait for while both are focused.
        assert_eq!(room.next(t0 + GAP), None);
        room.view(2, (Place::default(), false), false, None, t0 + ms(1000));
        assert_eq!(
            sent(&mut room, &both, t0 + ms(1000)),
            [(1, list(&["Bob laptop - - - unfocused"]))]
        );
        let away = t0 + ms(1000) + AWAY;
        assert_eq!(room.next(t0 + ms(1000) + GAP), Some(away));
        // Another unfocused view keeps the time it lost the focus.
        room.view(2, (at("/r", "a.rs", 1), true), false, None, t0 + ms(2000));
        sent(&mut room, &both, t0 + ms(2000));
        assert_eq!(sent(&mut room, &both, away - ms(1)), []);
        assert_eq!(
            sent(&mut room, &both, away),
            [(1, list(&["Bob laptop /r a.rs 1 away"]))]
        );
        assert_eq!(room.next(away), None);
        // Focused again: back at once.
        room.view(2, (at("/r", "a.rs", 1), true), true, None, away + GAP);
        assert_eq!(
            sent(&mut room, &both, away + GAP),
            [(1, list(&["Bob laptop /r a.rs 1 focused"]))]
        );
        // One that never sent a view is unfocused since it joined.
        let carol = Member {
            id: 3,
            name: "carol",
            display: "Carol",
            app: "pc",
        };
        let later = away + ms(5000);
        room.join(carol, later);
        assert_eq!(room.next(later), Some(later + AWAY));
    }

    #[test]
    fn a_dropped_app_reconnects_for_thirty_seconds_then_its_followers_stop() {
        let t0 = Instant::now();
        let mut room = Room::default();
        room.join(ALICE, t0);
        room.join(BOB, t0);
        room.view(1, (Place::default(), false), true, follows(BOB), t0);
        assert_eq!(room.following(1), follows(BOB).as_ref());
        sent(&mut room, &[ALICE, BOB], t0);
        room.leave(BOB, Left::Dropped, t0 + ms(10));
        // Gone twice: nothing more.
        room.leave(BOB, Left::Dropped, t0 + ms(20));
        assert_eq!(
            sent(&mut room, &[ALICE], t0 + GAP),
            [(1, list(&["Bob laptop - - - reconnecting"]))]
        );
        // While reconnecting, alice still follows him.
        assert_eq!(room.following(1), follows(BOB).as_ref());
        assert_eq!(room.next(t0 + GAP), Some(t0 + ms(10) + GRACE));
        // Over: gone, and followed no more.
        assert_eq!(
            sent(&mut room, &[ALICE], t0 + ms(10) + GRACE),
            [(1, vec![])]
        );
        assert_eq!(room.following(1), None);
        assert_eq!(room.next(t0 + ms(10) + GRACE), None);
        // Back within the grace: himself again, never "reconnecting".
        let t1 = t0 + ms(60_000);
        room.join(BOB, t1);
        room.view(1, (Place::default(), false), true, follows(BOB), t1);
        sent(&mut room, &[ALICE, BOB], t1);
        room.leave(BOB, Left::Dropped, t1);
        assert_eq!(
            sent(&mut room, &[ALICE], t1 + ms(500)),
            [(1, list(&["Bob laptop - - - reconnecting"]))]
        );
        room.join(BOB, t1 + ms(1000));
        assert_eq!(
            sent(&mut room, &[ALICE, BOB], t1 + ms(1000)),
            [
                (1, list(&["Bob laptop - - - unfocused"])),
                (2, list(&["alice mac - - - focused"]))
            ]
        );
        assert_eq!(room.following(1), follows(BOB).as_ref());
        // Another app of his connected: no "reconnecting" for the one that dropped.
        let desk = Member {
            id: 3,
            app: "desk",
            ..BOB
        };
        room.join(desk, t1 + ms(2000));
        room.leave(BOB, Left::Dropped, t1 + ms(2000));
        assert_eq!(
            sent(&mut room, &[ALICE, desk], t1 + ms(2000)),
            [
                (1, list(&["Bob desk - - - unfocused"])),
                (3, list(&["alice mac - - - focused"]))
            ]
        );
        // Another app of the person followed (or another person's of that app id) says goodbye:
        // still followed.
        let carol = Member {
            id: 5,
            name: "carol",
            display: "Carol",
            app: "desk",
        };
        room.join(carol, t1 + ms(2500));
        let other = Member {
            id: 6,
            app: "phone",
            ..BOB
        };
        room.join(other, t1 + ms(2500));
        room.view(
            1,
            (Place::default(), false),
            true,
            follows(desk),
            t1 + ms(2500),
        );
        room.leave(other, Left::Bye, t1 + ms(2600));
        room.leave(carol, Left::Bye, t1 + ms(2600));
        assert_eq!(room.following(1), follows(desk).as_ref());
        // Gone with `bye`: at once, and nobody follows it.
        room.view(
            1,
            (Place::default(), false),
            true,
            follows(desk),
            t1 + ms(3000),
        );
        room.leave(desk, Left::Bye, t1 + ms(3000));
        assert_eq!(room.following(1), None);
        // The one dropped before still waits; with a display of its own once desk is gone.
        assert_eq!(
            sent(&mut room, &[ALICE], t1 + ms(3000)),
            [(1, list(&["Bob laptop - - - reconnecting"]))]
        );
    }

    #[test]
    fn the_display_names_of_apps_pushed_out_of_the_grace_go() {
        let t0 = Instant::now();
        let mut room = Room::default();
        room.join(ALICE, t0);
        for i in 0..PERSON_GRACE_MOST as u64 + 1 {
            let app = format!("app{i}");
            let bob = Member {
                id: 10 + i,
                app: &app,
                ..BOB
            };
            room.join(bob, t0);
            room.leave(bob, Left::Dropped, t0 + ms(i));
        }
        let shown = sent(&mut room, &[ALICE], t0 + ms(10));
        assert_eq!(shown[0].1.len(), PERSON_GRACE_MOST);
        assert_eq!(room.displays.len(), PERSON_GRACE_MOST);
        assert!(!room.displays.contains_key(&("bob".into(), "app0".into())));
        // A display unknown (never left as one): the login.
        room.grace.left("dave", "x", t0 + ms(20));
        let shown = sent(&mut room, &[ALICE], t0 + ms(20) + GAP);
        assert!(
            shown[0].1.contains(&"dave x - - - reconnecting".to_owned()),
            "{shown:?}"
        );
    }

    #[test]
    fn an_app_closed_leaves_its_followers_unless_it_is_back() {
        let t0 = Instant::now();
        let mut room = Room::default();
        room.join(ALICE, t0);
        room.join(BOB, t0);
        room.view(1, (Place::default(), false), true, follows(BOB), t0);
        // Taken over: the new connection of bob's laptop is here first; still followed.
        let again = Member { id: 3, ..BOB };
        room.join(again, t0);
        room.leave(BOB, Left::Replaced, t0);
        assert_eq!(room.following(1), follows(BOB).as_ref());
        // Closed with no app back (off the Sharing list): followed no more, and no grace.
        room.leave(again, Left::Replaced, t0);
        assert_eq!(room.following(1), None);
        assert_eq!(sent(&mut room, &[ALICE], t0), [(1, vec![])]);
    }

    #[test]
    fn an_app_no_longer_connected_leaves_at_the_next_list_and_nothing_waits_for_it() {
        let t0 = Instant::now();
        let mut room = Room::default();
        room.join(ALICE, t0);
        room.join(BOB, t0);
        room.view(1, (Place::default(), false), true, follows(BOB), t0);
        sent(&mut room, &[ALICE, BOB], t0);
        // A change within the gap: kept for bob, due later.
        room.view(
            1,
            (at("/r", "a.rs", 1), true),
            true,
            follows(BOB),
            t0 + ms(10),
        );
        sent(&mut room, &[ALICE, BOB], t0 + ms(10));
        assert_eq!(room.next(t0 + ms(10)), Some(t0 + GAP));
        // Bob's session is gone (taken over) before it says so: forgotten at the next list,
        // nothing of his waits (no time already past), and alice follows him no more.
        assert_eq!(sent(&mut room, &[ALICE], t0 + GAP + GAP), [(1, vec![])]);
        assert_eq!(room.next(t0 + GAP + GAP), None);
        assert_eq!(room.following(1), None);
    }

    #[test]
    fn grace_says_who_waits_and_when_the_first_ends() {
        let t0 = Instant::now();
        let mut grace = Grace::default();
        assert_eq!(grace.next(), None);
        grace.left("bob", "b", t0 + ms(5));
        grace.left("bob", "a", t0);
        assert_eq!(grace.next(), Some(t0 + GRACE));
        let waiting: Vec<_> = grace.waiting(t0 + ms(1)).collect();
        assert_eq!(waiting, [("bob", "a"), ("bob", "b")]);
        let waiting: Vec<_> = grace.waiting(t0 + GRACE).collect();
        assert_eq!(waiting, [("bob", "b")]);
    }
}

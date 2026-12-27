use std::collections::BTreeMap;

use super::*;

/// The people of these tests: logins and display names.
const PEOPLE: &[(&str, &str)] = &[
    ("alice", "Alice"),
    ("bob", "Bobby"),
    ("bo", ""),
    ("carol", "Carol Ann"),
    ("dave", "Ana"),
    ("erin", "ana"),
    ("frank", "Bob"),
    ("gus", "Zoë"),
];

fn found(body: &str) -> Vec<String> {
    parse(body, PEOPLE, "alice")
}

#[test]
fn a_mention_is_an_at_then_a_login() {
    assert_eq!(found("@bob look"), ["bob"]);
    assert_eq!(found("hi @bob, and @bo."), ["bob", "bo"]);
    assert_eq!(found("(@bob)"), ["bob"]);
    assert_eq!(found("-@bob"), ["bob"]);
    assert_eq!(found("@@bob"), ["bob"]);
    // Within a word, or running into a longer name: text.
    assert_eq!(found("me@bob.dev"), Vec::<String>::new());
    assert_eq!(found("x_@bob"), Vec::<String>::new());
    assert_eq!(found("é@bob"), Vec::<String>::new());
    assert_eq!(found("@bobcat @bob-x @bob_x @bob9"), Vec::<String>::new());
    // Unknown names, a lone `@` and a login's other case stay text.
    assert_eq!(found("@nobody @ @ BOB @Bo"), Vec::<String>::new());
    // The longest that fits: `@bob` is bob, not bo.
    assert_eq!(found("@bob @bo"), ["bob", "bo"]);
}

#[test]
fn a_display_name_counts_when_spaceless_unique_and_not_a_login() {
    // Letter case aside, ending where a name ends.
    assert_eq!(found("@bobby! @BOBBY"), ["bob"]);
    assert_eq!(found("@zoË's"), ["gus"]);
    assert_eq!(found("@Zoëx"), Vec::<String>::new());
    // "Carol Ann" has a space; "Ana" and "ana" are two people's; "Bob" is bob's login.
    assert_eq!(found("@Carol @Ana @ana @Bob @carol"), ["carol"]);
    assert_eq!(found("@Carol Ann"), Vec::<String>::new());
}

#[test]
fn the_longest_name_that_ends_there_wins() {
    // "@bo.b" is bo then text, unless someone is shown as "Bo.b".
    assert_eq!(found("@bo.b"), ["bo"]);
    let dotted = [("bo", ""), ("hal", "Bo.b")];
    assert_eq!(parse("@bo.b", &dotted, "x"), ["hal"]);
    let reversed = [("hal", "Bo.b"), ("bo", "")];
    assert_eq!(parse("@bo.b and @bo", &reversed, "x"), ["hal", "bo"]);
}

#[test]
fn self_mentions_repeats_and_names_past_eight_are_left_out() {
    assert_eq!(found("@alice @Alice @bob @bob @Bobby"), ["bob"]);
    let many: Vec<(String, String)> = (0..12).map(|i| (format!("u{i}"), String::new())).collect();
    let people: Vec<(&str, &str)> = many.iter().map(|(l, d)| (l.as_str(), d.as_str())).collect();
    let body: String = (0..12).rev().map(|i| format!("@u{i} ")).collect();
    let named = parse(&body, &people, "u11");
    let expected: Vec<String> = (2..11).rev().map(|i| format!("u{i}")).collect();
    assert_eq!(named, expected[..PER_COMMENT]);
    // An invalid login on the list is never a name, nor is its display name.
    let odd = [("Bad Login", "Odd"), ("x", "")];
    assert_eq!(parse("@Bad @Odd @x", &odd, "nobody"), ["x"]);
}

/// A small deterministic generator for the property tests (no `proptest` in the workspace).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }
}

#[test]
fn any_body_names_only_listed_people_once_at_most_eight_never_the_author() {
    let pieces = [
        "@", "@bob", "@bo", "@Bobby", "@zoë", "@Ana", "@carol", "@dave", "@erin", "@frank", "@gus",
        "@alice", " ", "x", "_", "-", ".", "é", "\n", "@@", "Bob", "ZOË", "🐝",
    ];
    let logins: Vec<&str> = PEOPLE.iter().map(|(login, _)| *login).collect();
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for _ in 0..2000 {
        let body: String = (0..rng.below(40)).map(|_| *rng.pick(&pieces)).collect();
        let author = *rng.pick(&logins);
        let named = parse(&body, PEOPLE, author);
        assert!(named.len() <= PER_COMMENT, "{body:?}");
        assert!(!named.iter().any(|n| n == author), "{body:?}");
        assert!(
            named.iter().all(|n| logins.contains(&n.as_str())),
            "{body:?}"
        );
        let mut unique = named.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), named.len(), "{body:?}");
        // Each one found is named in the body.
        assert!(
            named.iter().all(|n| body.contains(&format!("@{n}")) || {
                let display = PEOPLE
                    .iter()
                    .find(|(l, _)| l == n)
                    .map(|(_, d)| d.to_lowercase());
                display.is_some_and(|d| body.to_lowercase().contains(&format!("@{d}")))
            }),
            "{body:?} {named:?}"
        );
        // Every login written plainly between spaces is found, up to the cap.
        let plain: Vec<&str> = logins
            .iter()
            .copied()
            .filter(|l| *l != author && format!(" {body} ").contains(&format!(" @{l} ")))
            .collect();
        if named.len() < PER_COMMENT {
            assert!(
                plain.iter().all(|l| named.iter().any(|n| n == l)),
                "{body:?}"
            );
        }
    }
}

/// The comment `id` of `worktree`, by alice at 7 ms, on `a.rs` line 3.
fn at(worktree: &str, id: u64) -> Commented<'_> {
    Commented {
        worktree,
        id,
        file: "a.rs",
        line: 3,
        by: "alice",
        ms: 7,
    }
}

struct Fixture {
    tmp: tempfile::TempDir,
    mentions: Mentions,
}

impl Fixture {
    fn new() -> Self {
        Self::with_limit(FILE_LIMIT)
    }

    fn with_limit(limit: u64) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let mentions = Mentions::with_limit(tmp.path().join("hive/mentions.json"), limit);
        Self { tmp, mentions }
    }

    fn file(&self) -> PathBuf {
        self.tmp.path().join("hive/mentions.json")
    }

    fn set(&self, worktree: &str, comment: u64, logins: &[&str]) -> Vec<String> {
        let logins: Vec<String> = logins.iter().map(|l| (*l).to_owned()).collect();
        self.mentions.set(&at(worktree, comment), &logins).unwrap()
    }

    /// `login`'s mentions as (comment, read).
    fn of(&self, login: &str) -> Vec<(u64, bool)> {
        let list = self.mentions.list(login);
        list.iter().map(|m| (m.comment, m.read)).collect()
    }

    fn again(&self) -> Mentions {
        Mentions::load(self.file())
    }
}

#[test]
fn a_comment_s_mentions_are_kept_per_person_across_restarts() {
    let fx = Fixture::new();
    assert_eq!(fx.mentions.list("bob"), []);
    assert_eq!(fx.set("/r", 1, &[]), Vec::<String>::new());
    assert!(!fx.file().exists());
    assert_eq!(fx.set("/r", 1, &["bob", "carol"]), ["bob", "carol"]);
    let bob = fx.mentions.list("bob");
    assert_eq!(
        bob,
        [Mention {
            id: "1".into(),
            worktree: "/r".into(),
            comment: 1,
            file: "a.rs".into(),
            line: 3,
            by: "alice".into(),
            ms: 7,
            read: false,
            quiet: false,
        }]
    );
    assert_eq!(fx.mentions.list("carol")[0].id, "2");
    // Private, and read back by the next run.
    #[cfg(unix)]
    assert_eq!(
        crate::mode::of(&std::fs::metadata(fx.file()).unwrap()) & 0o777,
        0o600
    );
    assert_eq!(fx.again().list("bob"), bob);
    // The same comment again: nothing changes, nothing is told.
    assert_eq!(fx.set("/r", 1, &["bob", "carol"]), Vec::<String>::new());
    // Another worktree's comment 1 is another comment.
    assert_eq!(fx.set("/s", 1, &["bob"]), ["bob"]);
    assert_eq!(fx.of("bob"), [(1, false), (1, false)]);
}

#[test]
fn an_edit_adds_and_removes_mentions_and_a_delete_removes_them_all() {
    let fx = Fixture::new();
    fx.set("/r", 1, &["bob", "carol"]);
    fx.set("/r", 2, &["bob"]);
    assert!(fx.mentions.read("bob", "1").unwrap());
    // Edited to name bob and dave: carol loses hers, dave gets one, bob keeps his as read.
    assert_eq!(fx.set("/r", 1, &["bob", "dave"]), ["carol", "dave"]);
    assert_eq!(fx.of("bob"), [(1, true), (2, false)]);
    assert_eq!(fx.mentions.list("carol"), []);
    assert_eq!(fx.mentions.list("dave")[0].id, "4");
    // Deleted: every mention of it goes; the file keeps no empty person.
    assert_eq!(fx.set("/r", 1, &[]), ["bob", "dave"]);
    assert_eq!(fx.of("bob"), [(2, false)]);
    let json = std::fs::read_to_string(fx.file()).unwrap();
    assert_eq!(
        json,
        r#"{"next":4,"people":{"bob":[{"id":"3","worktree":"/r","comment":2,"file":"a.rs","line":3,"by":"alice","ms":7,"read":false}]}}"#
    );
}

#[test]
fn reading_a_mention_is_per_person() {
    let fx = Fixture::new();
    fx.set("/r", 1, &["bob", "carol"]);
    assert!(!fx.mentions.read("carol", "1").unwrap());
    assert!(!fx.mentions.read("nobody", "1").unwrap());
    assert!(fx.mentions.read("bob", "1").unwrap());
    assert!(!fx.mentions.read("bob", "1").unwrap());
    assert_eq!(fx.of("bob"), [(1, true)]);
    assert_eq!(fx.of("carol"), [(1, false)]);
    assert!(fx.again().list("bob")[0].read);
}

#[test]
fn a_person_removed_or_a_worktree_gone_drops_their_mentions() {
    let fx = Fixture::new();
    assert!(fx.mentions.is_empty());
    fx.set("/r", 1, &["bob", "carol"]);
    fx.set("/s", 1, &["bob"]);
    assert!(!fx.mentions.is_empty());
    let saved = std::fs::read(fx.file()).unwrap();
    // Nothing of theirs: not written again.
    std::fs::write(fx.file(), b"untouched").unwrap();
    let none = fx.mentions.forget(|login, _| login == "nobody").unwrap();
    assert!(none.is_empty());
    assert_eq!(std::fs::read(fx.file()).unwrap(), b"untouched");
    std::fs::write(fx.file(), &saved).unwrap();
    let carol = fx.mentions.forget(|login, _| login == "carol").unwrap();
    assert_eq!(carol, ["carol"]);
    assert_eq!(fx.mentions.list("carol"), []);
    let bob = fx.mentions.forget(|_, m| m.worktree == "/r").unwrap();
    assert_eq!(bob, ["bob"]);
    assert_eq!(fx.of("bob"), [(1, false)]);
    assert_eq!(fx.again().list("bob")[0].worktree, "/s");
    assert!(
        !std::fs::read_to_string(fx.file())
            .unwrap()
            .contains("carol")
    );
}

#[test]
fn a_person_keeps_a_hundred_the_oldest_read_going_first() {
    let fx = Fixture::new();
    for comment in 1..=MENTIONS_MOST as u64 {
        fx.set("/r", comment, &["bob"]);
    }
    assert!(fx.mentions.read("bob", "50").unwrap());
    assert!(fx.mentions.read("bob", "60").unwrap());
    fx.set("/r", 101, &["bob"]);
    let comments: Vec<u64> = fx.of("bob").iter().map(|(c, _)| *c).collect();
    assert_eq!(comments.len(), MENTIONS_MOST);
    assert!(
        !comments.contains(&50) && comments.contains(&60),
        "{comments:?}"
    );
    fx.set("/r", 102, &["bob"]);
    fx.set("/r", 103, &["bob"]);
    // No read one left: the oldest.
    let comments: Vec<u64> = fx.of("bob").iter().map(|(c, _)| *c).collect();
    assert_eq!(comments[..2], [2, 3]);
    assert_eq!(comments.last(), Some(&103));
    assert!(!comments.contains(&60));
}

#[test]
fn the_file_is_capped_from_whoever_has_the_most() {
    let fx = Fixture::new();
    fx.set("/r", 1, &["bob"]);
    let one = std::fs::read(fx.file()).unwrap().len() as u64;
    // Room for about three mentions.
    let fx = Fixture::with_limit(one * 3);
    fx.set("/r", 1, &["bob"]);
    fx.set("/r", 2, &["carol"]);
    fx.set("/r", 3, &["bob"]);
    assert!(fx.mentions.read("bob", "3").unwrap());
    fx.set("/r", 4, &["dave"]);
    fx.set("/r", 5, &["carol"]);
    let all = |fx: &Fixture| {
        let mut all: Vec<u64> = ["bob", "carol", "dave"]
            .iter()
            .flat_map(|p| fx.of(p))
            .map(|(c, _)| c)
            .collect();
        all.sort();
        all
    };
    // Bob's read one (3) went first, then carol's own oldest (2): never another's.
    assert_eq!(all(&fx), [1, 4, 5]);
    // Dave, now with the most, gives up his own.
    fx.set("/r", 6, &["dave"]);
    assert_eq!(all(&fx), [1, 5, 6]);
    // A tie: the first by login gives one up (bob, carol and dave have one each).
    fx.set("/r", 7, &["erin"]);
    assert_eq!(all(&fx), [5, 6]);
    assert_eq!(fx.of("erin"), [(7, false)]);
    assert!(std::fs::read(fx.file()).unwrap().len() as u64 <= one * 3);
    // Too small for even one: it goes at once, the ids still counting.
    let small = Fixture::with_limit(one - 1);
    assert_eq!(small.set("/r", 1, &["bob"]), ["bob"]);
    assert_eq!(small.mentions.list("bob"), []);
    let json = std::fs::read_to_string(small.file()).unwrap();
    assert_eq!(json, r#"{"next":1,"people":{}}"#);
    // Too small for the file itself: refused, nothing changed.
    let tiny = Fixture::with_limit(json.len() as u64 - 1);
    let err = tiny
        .mentions
        .set(&at("/r", 1), &["bob".to_owned()])
        .unwrap_err();
    assert_eq!(err.to_string(), "mentions.json would be over 21 bytes");
    assert_eq!(tiny.mentions.list("bob"), []);
    assert!(!tiny.file().exists());
}

#[test]
fn a_corrupt_file_is_moved_aside_and_none_are_kept() {
    let fx = Fixture::new();
    let long = vec![b' '; FILE_LIMIT as usize + 1];
    std::fs::create_dir_all(fx.file().parent().unwrap()).unwrap();
    for bad in [
        &b"{not json"[..],
        &br#"{"next":1,"people":[]}"#[..],
        &long[..],
    ] {
        std::fs::write(fx.file(), bad).unwrap();
        let mentions = fx.again();
        assert_eq!(mentions.list("bob"), []);
        assert!(!fx.file().exists());
        let aside = fx.file().with_extension("json.corrupt");
        assert_eq!(std::fs::read(aside).unwrap(), bad);
        // Kept anew from there.
        mentions.set(&at("/r", 1), &["bob".to_owned()]).unwrap();
        assert_eq!(fx.again().list("bob")[0].id, "1");
        std::fs::remove_file(fx.file()).unwrap();
    }
    // A folder that cannot be written: the change is refused and not kept.
    let blocked = Mentions::load(fx.file().join("x/mentions.json"));
    std::fs::write(fx.file(), b"").unwrap();
    assert!(blocked.set(&at("/r", 1), &["bob".into()]).is_err());
    assert_eq!(blocked.list("bob"), []);
}

/// A mentions file of `next` and `people`, each mention by its id.
fn file_of(next: u64, people: &[(&str, &[&str])]) -> Vec<u8> {
    let mention = |id: &str| Mention {
        id: id.to_owned(),
        worktree: "/r".into(),
        comment: 1,
        file: "a.rs".into(),
        line: 3,
        by: "alice".into(),
        ms: 7,
        read: false,
        quiet: false,
    };
    let people: BTreeMap<&str, Vec<Mention>> = people
        .iter()
        .map(|(login, ids)| (*login, ids.iter().map(|id| mention(id)).collect()))
        .collect();
    serde_json::to_vec(&serde_json::json!({"next": next, "people": people})).unwrap()
}

#[test]
fn a_file_that_does_not_hold_together_is_corrupt() {
    let fx = Fixture::new();
    std::fs::create_dir_all(fx.file().parent().unwrap()).unwrap();
    let hundred: Vec<String> = (1..=MENTIONS_MOST + 1).map(|i| i.to_string()).collect();
    let hundred: Vec<&str> = hundred.iter().map(String::as_str).collect();
    let bad = [
        // An id past the last one given, an id given twice (for one person or two), one that is
        // not a number, a login that is not one, too many mentions.
        file_of(1, &[("bob", &["2"])]),
        file_of(2, &[("bob", &["1", "1"])]),
        file_of(2, &[("bob", &["1"]), ("carol", &["1"])]),
        file_of(2, &[("bob", &["x"])]),
        file_of(200, &[("bob", &hundred)]),
    ];
    for bad in bad {
        std::fs::write(fx.file(), &bad).unwrap();
        assert_eq!(
            fx.again().list("bob"),
            [],
            "{}",
            String::from_utf8_lossy(&bad)
        );
        assert!(!fx.file().exists());
    }
    // At the edges: the last id given, and a hundred.
    let good = [
        file_of(2, &[("bob", &["1"]), ("carol", &["2"])]),
        file_of(200, &[("bob", &hundred[..MENTIONS_MOST])]),
    ];
    for good in good {
        std::fs::write(fx.file(), &good).unwrap();
        assert!(!fx.again().list("bob").is_empty());
        assert_eq!(std::fs::read(fx.file()).unwrap(), good);
    }
}

#[test]
fn a_login_that_is_not_one_is_never_mentioned_nor_kept() {
    // The owner's login on a directory-backed host, say.
    let people = [("john.doe", "John"), ("bob", "Bobby")];
    assert_eq!(parse("@John @john.doe @Bobby", &people, "x"), ["bob"]);
    // Its display name is no one's then: it clashes with nothing.
    let clash = [("John", "bob2"), ("carol", "John")];
    assert_eq!(parse("@john @bob2", &clash, "x"), ["carol"]);
    let fx = Fixture::new();
    let err = fx
        .mentions
        .set(&at("/r", 1), &["bob".into(), "john.doe".into()])
        .unwrap_err();
    assert!(err.to_string().contains("john.doe"), "{err}");
    assert_eq!(fx.mentions.list("bob"), []);
    assert!(!fx.file().exists());
    // One in the file: only theirs go, everyone else's stay, the file in place.
    std::fs::create_dir_all(fx.file().parent().unwrap()).unwrap();
    let file = file_of(
        3,
        &[("bob", &["1"]), ("John.Doe", &["2"]), ("carol", &["3"])],
    );
    std::fs::write(fx.file(), &file).unwrap();
    let mentions = fx.again();
    assert_eq!(mentions.list("bob")[0].id, "1");
    assert_eq!(mentions.list("carol")[0].id, "3");
    assert_eq!(mentions.list("John.Doe"), []);
    assert_eq!(std::fs::read(fx.file()).unwrap(), file);
    assert!(!fx.file().with_extension("json.corrupt").exists());
    mentions.set(&at("/r", 9), &["bob".into()]).unwrap();
    let saved = std::fs::read_to_string(fx.file()).unwrap();
    assert!(!saved.contains("John.Doe"), "{saved}");
}

#[test]
fn ids_never_wrap() {
    let fx = Fixture::new();
    std::fs::create_dir_all(fx.file().parent().unwrap()).unwrap();
    let full = file_of(u64::MAX, &[("bob", &["1"])]);
    std::fs::write(fx.file(), &full).unwrap();
    let mentions = fx.again();
    let err = mentions.set(&at("/s", 2), &["carol".into()]).unwrap_err();
    assert_eq!(err.to_string(), "no mention ids are left");
    assert_eq!(mentions.list("carol"), []);
    assert_eq!(std::fs::read(fx.file()).unwrap(), full);
}

#[test]
fn a_corrupt_file_that_cannot_be_moved_stays() {
    let fx = Fixture::new();
    // Its aside name taken by a folder that is not empty: the rename fails.
    let aside = fx.file().with_extension("json.corrupt");
    std::fs::create_dir_all(aside.join("x")).unwrap();
    std::fs::write(fx.file(), b"{").unwrap();
    assert_eq!(fx.again().list("bob"), []);
    assert_eq!(std::fs::read(fx.file()).unwrap(), b"{");
}

#[test]
fn any_sequence_of_changes_keeps_the_caps_and_reads_back() {
    let logins = ["bob", "carol", "dave", "erin"];
    let worktrees = ["/r", "/s"];
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    for round in 0..4 {
        let limit = [FILE_LIMIT, 4096, 2048, 30_000][round];
        let fx = Fixture::with_limit(limit);
        for _ in 0..600 {
            match rng.below(10) {
                0 => {
                    let login = *rng.pick(&logins);
                    let list = fx.mentions.list(login);
                    if !list.is_empty() {
                        let id = list[rng.below(list.len())].id.clone();
                        fx.mentions.read(login, &id).unwrap();
                    }
                }
                1 => {
                    let gone = *rng.pick(&worktrees);
                    fx.mentions.forget(|_, m| m.worktree == gone).unwrap();
                }
                _ => {
                    let named: Vec<&str> = logins
                        .iter()
                        .copied()
                        .filter(|_| rng.below(2) == 0)
                        .collect();
                    let comment = rng.below(150) as u64;
                    fx.set(rng.pick(&worktrees), comment, &named);
                }
            }
            for login in logins {
                let list = fx.mentions.list(login);
                assert!(list.len() <= MENTIONS_MOST);
                // Oldest first, one per comment.
                let ids: Vec<u64> = list.iter().map(|m| m.id.parse().unwrap()).collect();
                assert!(ids.windows(2).all(|w| w[0] < w[1]), "{ids:?}");
                let mut comments: Vec<(&str, u64)> = list
                    .iter()
                    .map(|m| (m.worktree.as_str(), m.comment))
                    .collect();
                comments.sort();
                comments.dedup();
                assert_eq!(comments.len(), list.len());
            }
        }
        if fx.file().exists() {
            assert!(std::fs::read(fx.file()).unwrap().len() as u64 <= limit);
            let again = fx.again();
            for login in logins {
                assert_eq!(again.list(login), fx.mentions.list(login));
            }
        }
    }
}

#[test]
fn a_person_named_again_soon_gets_their_mention_back_unread() {
    let fx = Fixture::new();
    let start = std::time::Instant::now();
    let set = |comment, logins: &[&str], secs| {
        let logins: Vec<String> = logins.iter().map(|l| (*l).to_owned()).collect();
        let now = start + std::time::Duration::from_secs(secs);
        fx.mentions
            .set_at(&at("/r", comment), &logins, now)
            .unwrap()
    };
    set(1, &["bob"], 0);
    set(2, &["bob"], 0);
    let first = fx.mentions.list("bob")[0].id.clone();
    fx.mentions.read("bob", &first).unwrap();
    // An edit takes bob away, another names him again within ten minutes: the same mention, in
    // its place, unread again.
    assert_eq!(set(1, &[], 10), ["bob"]);
    assert_eq!(set(1, &["bob"], 20), ["bob"]);
    let ids: Vec<(String, bool)> = (fx.mentions.list("bob").into_iter())
        .map(|m| (m.id, m.read))
        .collect();
    assert_eq!(ids, [(first.clone(), false), ("2".to_owned(), false)]);
    // Later than that: a new one.
    set(1, &[], 30);
    set(1, &["bob"], 30 + AGAIN.as_secs());
    let last = fx.mentions.list("bob").pop().unwrap();
    assert_eq!((last.comment, last.id), (1, "3".to_owned()));
    // Another comment's mention is never his back.
    set(2, &[], 2000);
    set(3, &["bob"], 2001);
    let ids: Vec<String> = fx.mentions.list("bob").into_iter().map(|m| m.id).collect();
    assert_eq!(ids, ["3", "4"]);
    // Given back to a full list: its oldest goes, as for a new one.
    let full: Vec<u64> = (500..500 + MENTIONS_MOST as u64).collect();
    for comment in &full {
        set(*comment, &["dave"], 2500);
    }
    // Back to a list one short: all kept, it in its place.
    set(500, &[], 2500);
    set(500, &["dave"], 2500);
    let list = fx.mentions.list("dave");
    assert_eq!((list.len(), list[0].comment), (MENTIONS_MOST, 500));
    set(500, &[], 2500);
    set(1000, &["dave"], 2500);
    set(500, &["dave"], 2500);
    let list = fx.mentions.list("dave");
    assert_eq!(list.len(), MENTIONS_MOST);
    assert_eq!(list[0].comment, 501);
    // Only the last few hundred are remembered.
    for comment in 10..10 + 300 {
        set(comment, &["carol"], 3000);
        set(comment, &[], 3000);
    }
    set(10, &["carol"], 3001);
    assert_ne!(fx.mentions.list("carol")[0].id, "5");
}

#[test]
fn a_change_that_cannot_be_saved_leaves_what_is_remembered_as_it_was() {
    let fx = Fixture::new();
    let start = std::time::Instant::now();
    let set = |logins: &[&str]| {
        let logins: Vec<String> = logins.iter().map(|l| (*l).to_owned()).collect();
        fx.mentions.set_at(&at("/r", 1), &logins, start)
    };
    set(&["bob"]).unwrap();
    let first = fx.mentions.list("bob")[0].id.clone();
    set(&[]).unwrap();
    // Naming him again cannot be saved: his taken mention is still remembered.
    std::fs::remove_file(fx.file()).unwrap();
    std::fs::create_dir(fx.file()).unwrap();
    assert!(set(&["bob"]).is_err());
    std::fs::remove_dir(fx.file()).unwrap();
    set(&["bob"]).unwrap();
    assert_eq!(fx.mentions.list("bob")[0].id, first);
}

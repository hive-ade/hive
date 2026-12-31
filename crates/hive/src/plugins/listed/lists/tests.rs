//! Unix only: the child is a script.
#![cfg(unix)]

use serde_json::json;

use super::super::tests::{body, entry_of, zig};
use super::*;

/// The lists of the other modules' tests: no key, a child that is a script, and the servers given.
impl Lists {
    /// Hive's own servers are `own` and the list that came with it is `carried`; the child runs
    /// `script`, and what it says is taken as signed.
    pub fn test(
        dir: &Path,
        (carried, own): (&str, Vec<Pin>),
        script: &str,
    ) -> (Self, mpsc::UnboundedReceiver<Changed>) {
        let carried = List::parse(carried.as_bytes()).unwrap();
        let args = vec!["-c".into(), script.into(), "sh".into()];
        let what = (dir.join("plugin-list.json"), "/bin/sh".into(), args);
        Self::with(what, (carried, own), |_, _| Ok(()))
    }

    /// A list of no plugin, read again as it is.
    pub fn none(dir: &Path, own: Vec<Pin>) -> (Self, mpsc::UnboundedReceiver<Changed>) {
        let list = r#"{"schema":1,"serial":1,"made":"2026-12-30","plugins":[]}"#;
        Self::test(
            dir,
            (list, own),
            &format!("printf '%s\\n' signature '{list}'"),
        )
    }
}

/// A list Hive came with: serial 5, no plugin.
fn carried() -> List {
    List::parse(body(5, &[]).as_bytes()).unwrap()
}

/// The file of the list `serial` of `plugins`.
fn signed_file(serial: u64, plugins: &[serde_json::Value]) -> String {
    format!("signature\n{}", body(serial, plugins))
}

/// Only what starts with `signature` is signed.
fn check(signature: &str, _: &[u8]) -> Result<(), Refused> {
    let right = signature.starts_with("signature");
    right.then_some(()).ok_or(Refused::Unsigned)
}

struct Fixture {
    tmp: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        Self { tmp }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.tmp.path().join(name)
    }

    fn copy(&self) -> PathBuf {
        self.path("plugin-list.json")
    }

    /// The next read is of `file`.
    fn serves(&self, file: &str) {
        std::fs::write(self.path("served"), file).unwrap();
    }

    /// The lists whose child runs `script`, with this fixture's folder as `$0`.
    fn running(&self, script: &str) -> (Lists, mpsc::UnboundedReceiver<Changed>) {
        let folder = self.tmp.path().display().to_string();
        let args = vec!["-c".into(), script.into(), folder];
        let what = (self.copy(), "/bin/sh".into(), args);
        Lists::with(what, (carried(), crate::servers::pins()), check)
    }

    /// Those that read what [`Fixture::serves`], each read a line of `runs`.
    fn lists(&self) -> (Lists, mpsc::UnboundedReceiver<Changed>) {
        self.running("echo \"$*\" >> \"$0/runs\"; cat \"$0/served\"")
    }

    fn runs(&self) -> usize {
        let runs = std::fs::read_to_string(self.path("runs"));
        runs.unwrap_or_default().lines().count()
    }
}

fn mismatch(why: Refused) -> ServerFailure {
    failure(Kind::Mismatch, format!("{why}."))
}

fn told(changed: &mut mpsc::UnboundedReceiver<Changed>) -> Vec<Changed> {
    std::iter::from_fn(|| changed.try_recv().ok()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_newer_signed_list_takes_the_place_of_the_one_hive_came_with() {
    use std::os::unix::fs::PermissionsExt;
    let at = Fixture::new();
    let (lists, mut changed) = at.lists();
    assert_eq!((lists.list().serial, told(&mut changed)), (5, vec![]));
    let quiet = Reading {
        reading: false,
        problem: None,
    };
    assert_eq!(lists.reading(), quiet);
    // Nothing is read by asking.
    assert_eq!((at.runs(), at.copy().exists()), (0, false));

    let file = signed_file(6, &[entry_of(&zig("1.0.0"), json!({}))]);
    at.serves(&file);
    assert_eq!(lists.anew().await, Ok(()));
    assert_eq!((lists.list().serial, lists.reading()), (6, quiet));
    let all = [Changed::Reading, Changed::List, Changed::Reading];
    assert_eq!(told(&mut changed), all);
    // The child was asked for the list and nothing else.
    assert_eq!(std::fs::read_to_string(at.path("runs")).unwrap(), "list\n");
    // Kept as it was signed, the user's alone.
    assert_eq!(std::fs::read_to_string(at.copy()).unwrap(), file);
    let mode = std::fs::metadata(at.copy()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    // The same again changes nothing, nor does another signature of it.
    for file in [file.clone(), file.replacen("signature", "signature2", 1)] {
        at.serves(&file);
        assert_eq!(lists.anew().await, Ok(()));
        assert_eq!(told(&mut changed), [Changed::Reading; 2]);
    }
    // The next service starts from it.
    let (next, _) = at.lists();
    assert_eq!(next.list(), lists.list());
    assert!(next.pin("zig").unwrap().1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_list_that_is_not_right_never_takes_the_place_of_the_last_good_one() {
    let at = Fixture::new();
    let (lists, mut changed) = at.lists();
    let good = signed_file(7, &[]);
    at.serves(&good);
    lists.anew().await.unwrap();
    told(&mut changed);
    let other = signed_file(7, &[entry_of(&zig("1.0.0"), json!({}))]);
    for (file, why) in [
        (format!("another\n{}", body(8, &[])), Refused::Unsigned),
        (String::new(), Refused::Unsigned),
        (signed_file(6, &[]), Refused::Older { has: 7, got: 6 }),
        (other, Refused::Changed(7)),
        (
            format!("signature\n{}", " ".repeat(LIMIT)),
            Refused::TooLarge,
        ),
        (
            signed_file(8, &[]).replace("2026-12-30", "never"),
            Refused::Broken("it has no date".into()),
        ),
    ] {
        at.serves(&file);
        let why = mismatch(why);
        assert_eq!(lists.anew().await, Err(why.clone()));
        // Told with the list, which is the same.
        assert_eq!(lists.reading().problem, Some(why));
        assert_eq!(lists.list().serial, 7);
        assert_eq!(told(&mut changed), [Changed::Reading; 2]);
        assert_eq!(std::fs::read_to_string(at.copy()).unwrap(), good);
    }
    // The next good one ends it.
    at.serves(&signed_file(8, &[]));
    lists.anew().await.unwrap();
    assert_eq!((lists.reading().problem, lists.list().serial), (None, 8));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_that_is_changed_or_older_is_not_used() {
    let at = Fixture::new();
    for (copy, serial, used) in [
        (signed_file(6, &[]), 6, true),
        // The very one Hive came with.
        (signed_file(5, &[]), 5, true),
        // Of before this Hive.
        (signed_file(4, &[]), 5, false),
        (format!("changed\n{}", body(9, &[])), 5, false),
        ("nonsense".into(), 5, false),
    ] {
        std::fs::write(at.copy(), copy).unwrap();
        let (lists, _) = at.lists();
        assert_eq!(lists.list().serial, serial);
        // One that is not used says nothing of when the list was read.
        assert_eq!(lists.due(ListRead::Opened, now()), !used);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_that_fails_says_why_and_keeps_the_list() {
    let at = Fixture::new();
    let said = failure(Kind::Network, "no network\u{202e}");
    let line = serde_json::to_string(&said).unwrap();
    let ended = failure(Kind::Other, "Reading it ended before it was done.");
    for (script, why) in [
        (
            format!("printf '%s' '{line}' >&2; exit 1"),
            failure(Kind::Network, "no network"),
        ),
        ("echo nonsense >&2; exit 1".into(), ended.clone()),
        // What a failed child wrote is no list.
        (
            format!("printf '%s' '{}'; exit 1", signed_file(9, &[])),
            ended,
        ),
    ] {
        let (lists, _changed) = at.running(&script);
        assert_eq!(lists.anew().await, Err(why.clone()));
        assert_eq!(
            (lists.list().serial, lists.reading().problem),
            (5, Some(why))
        );
    }
    let what = (at.copy(), at.path("not there"), Vec::new());
    let (lists, _changed) = Lists::with(what, (carried(), Vec::new()), check);
    let why = lists.anew().await.unwrap_err();
    assert!(why.message.starts_with("Hive cannot read it: "), "{why:?}");
}

#[tokio::test]
async fn a_child_with_no_output_said_nothing() {
    assert_eq!(all(None::<tokio::process::ChildStdout>, 5).await, b"");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_child_that_never_ends_is_given_up_on() {
    let at = Fixture::new();
    let (mut lists, _changed) = at.running("exec sleep 60");
    Arc::get_mut(&mut lists.inner).unwrap().time = Duration::from_millis(100);
    let late = failure(Kind::Network, "It took more than 15 seconds to read it.");
    assert_eq!(lists.anew().await, Err(late));
}

#[tokio::test(flavor = "multi_thread")]
async fn clicks_that_come_while_it_is_read_share_the_next_read() {
    let at = Fixture::new();
    let go = at.path("go");
    let (lists, _changed) = at.running(
        "echo run >> \"$0/runs\"; while [ ! -e \"$0/go\" ]; do sleep 0.02; done; cat \"$0/served\"",
    );
    at.serves(&signed_file(6, &[]));
    let first = tokio::spawn({
        let lists = lists.clone();
        async move { lists.anew().await }
    });
    crate::waiting::wait_for(|| at.runs() == 1).await;
    assert!(lists.reading().reading);
    // Asked after it began: what it brings may be older than their click.
    let mut later: Vec<_> = (0..3).map(|_| Box::pin(lists.anew())).collect();
    for asked in &mut later {
        let soon = tokio::time::timeout(Duration::from_millis(1), asked.as_mut()).await;
        assert!(soon.is_err());
    }
    std::fs::write(go, "").unwrap();
    assert_eq!(first.await.unwrap(), Ok(()));
    for asked in later {
        assert_eq!(asked.await, Ok(()));
    }
    assert_eq!(at.runs(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn it_is_read_when_it_is_due() {
    use ListRead::{Again, Daily, Opened};
    let at = Fixture::new();
    let (lists, _changed) = at.lists();
    // Never read: at once.
    for why in [Opened, Again, Daily] {
        assert!(lists.due(why, now()));
    }
    at.serves(&signed_file(6, &[]));
    lists.anew().await.unwrap();
    let read = lists.kept().read.unwrap();
    let due = |after: u64| [Opened, Again, Daily].map(|why| lists.due(why, read + after));
    assert_eq!(due(0), [false, true, false]);
    assert_eq!(due(HOUR - 1), [false, true, false]);
    assert_eq!(due(HOUR), [true, true, false]);
    assert_eq!(due(DAY - 1), [true, true, false]);
    assert_eq!(due(DAY), [true, true, true]);
    // A clock set back does not keep it from being read.
    assert!(lists.due(Opened, read - 1) && lists.due(Daily, read - 1));

    // One that fails is tried again in an hour, not at each check.
    at.serves("");
    lists.kept().read = Some(read - DAY);
    lists.anew().await.unwrap_err();
    let tried = lists.kept().tried.unwrap();
    assert!(!lists.due(Daily, tried) && lists.due(Daily, tried + HOUR));

    // The next service knows when it was read, by its copy.
    let (next, _) = at.lists();
    assert!(!next.due(Daily, now()) && next.due(Daily, now() + 2 * DAY));
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_written_once_hive_is_being_uninstalled() {
    let at = Fixture::new();
    let (lists, _changed) = at.lists();
    lists.leave();
    at.serves(&signed_file(6, &[]));
    assert_eq!(lists.anew().await, Ok(()));
    assert!(!at.copy().exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_that_cannot_be_written_is_used_all_the_same() {
    let at = Fixture::new();
    std::fs::create_dir(at.copy()).unwrap();
    let (lists, _changed) = at.lists();
    at.serves(&signed_file(6, &[]));
    assert_eq!(lists.anew().await, Ok(()));
    assert_eq!(lists.list().serial, 6);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_is_the_lists_else_hives_own() {
    let at = Fixture::new();
    let (lists, _changed) = at.lists();
    let own = crate::servers::pins();
    let rust = own.iter().find(|pin| pin.plugin == "rust").unwrap();
    assert_eq!(lists.pin("rust"), Some((rust.clone(), false)));
    assert_eq!((lists.pin("zig"), lists.own("zig")), (None, None));
    let owned: Vec<_> = lists.owned().collect();
    assert_eq!(
        owned,
        own.iter()
            .map(|pin| pin.plugin.as_str())
            .collect::<Vec<_>>()
    );

    at.serves(&signed_file(6, &[entry_of(&zig("1.0.0"), json!({}))]));
    lists.anew().await.unwrap();
    let (pin, signed) = lists.pin("zig").unwrap();
    assert_eq!((pin.version.as_str(), signed), ("0.14.0", true));
    assert_eq!(lists.pin("rust"), Some((rust.clone(), false)));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_withdrawn_is_told_whole_and_taken_whole() {
    let at = Fixture::new();
    let (lists, mut changed) = at.lists();
    let gone = |versions: serde_json::Value| json!({ "withdrawn": { "date": "2026-12-30", "reason": "Bad.", "versions": versions } });
    let why = "Withdrawn from Hive's list on 2026-12-30: Bad.";
    for (versions, named) in [
        (json!("all"), None),
        (json!(["0.14.0"]), Some(vec!["0.14.0".to_owned()])),
    ] {
        let serial = lists.list().serial + 1;
        at.serves(&signed_file(
            serial,
            &[entry_of(&zig("1.0.0"), gone(versions))],
        ));
        lists.anew().await.unwrap();
        let told = Withdrawal {
            id: "zig".into(),
            versions: named,
            why: why.into(),
        };
        assert_eq!(lists.withdrawals(), (serial, vec![told]));
        assert_eq!(
            lists.withdrawn_server("zig", "0.14.0").as_deref(),
            Some(why)
        );
    }
    assert_eq!(lists.withdrawn_server("zig", "0.15.0"), None);

    // On a remote host, which reads none, from the app.
    let at = Fixture::new();
    let (there, mut remote) = at.lists();
    let (serial, gone) = lists.withdrawals();
    there.told(serial, gone);
    assert_eq!(told(&mut remote), [Changed::List]);
    assert_eq!(
        there.withdrawn_server("zig", "0.14.0").as_deref(),
        Some(why)
    );
    assert_eq!(there.withdrawn_server("zig", "0.15.0"), None);
    assert_eq!(there.withdrawn_server("rust", "0.14.0"), None);
    // Again the same: nothing changed.
    let (serial, gone) = lists.withdrawals();
    there.told(serial, gone);
    assert_eq!(told(&mut remote), []);
    // Bounded and cleaned, whatever an app says.
    let odd = |id: &str| Withdrawal {
        id: id.into(),
        versions: None,
        why: format!("\u{202e}{}", "x".repeat(1000)),
    };
    let mut many: Vec<_> = (0..WITHDRAWALS + 5)
        .map(|n| odd(&format!("p{n}")))
        .collect();
    many.insert(0, odd("../x"));
    let long = "9".repeat(WITHDRAWN_VERSION + 1);
    let versions = (0..WITHDRAWN_VERSIONS + 5).map(|n| n.to_string());
    let versions = [long, String::new()].into_iter().chain(versions);
    many[1].versions = Some(versions.collect());
    there.told(serial, many);
    let kept = there.kept().told.clone();
    assert_eq!((kept.len(), kept[0].id.as_str()), (WITHDRAWALS, "p0"));
    assert!(kept[0].why.chars().count() <= MESSAGE + 1 && !kept[0].why.contains('\u{202e}'));
    assert!(there.withdrawn_server("p1", "any").is_some());
    let versions = kept[0].versions.as_ref().unwrap();
    let last = (WITHDRAWN_VERSIONS - 3).to_string();
    assert_eq!(
        (versions.len(), versions.last()),
        (WITHDRAWN_VERSIONS - 2, Some(&last))
    );
    // An older list, of another app or on its way late, says less: it is left aside.
    drop(told(&mut remote));
    there.told(serial - 1, Vec::new());
    assert_eq!(told(&mut remote), []);
    assert!(there.withdrawn_server("p1", "any").is_some());
    // The whole of it each time: what is not said any more is over.
    there.told(serial + 1, Vec::new());
    assert_eq!(there.withdrawn_server("p1", "any"), None);
    there.told(serial, vec![odd("p1")]);
    assert_eq!(there.withdrawn_server("p1", "any"), None);
    drop(told(&mut changed));
}

#[test]
fn the_list_hive_uses_is_checked_by_its_own_keys_and_kept_beside_its_settings() {
    let at = Fixture::new();
    let copy = file(&at.path("settings.json"));
    assert_eq!(copy, at.copy());
    // Signed by nobody: the one Hive came with stays, whatever the copy says.
    std::fs::write(&copy, signed_file(99, &[])).unwrap();
    let (lists, _changed) = Lists::new(copy, at.path("hive-plugins"));
    assert_eq!(*lists.list(), List::carried());
    assert_eq!(lists.inner.time, TIME);
}

#[test]
fn a_list_older_than_the_one_a_host_came_with_says_nothing_to_it() {
    let at = Fixture::new();
    let (there, _changed) = at.lists();
    let own = there.list().serial;
    assert!(own > 1);
    let gone = || {
        vec![Withdrawal {
            id: "zig".into(),
            versions: None,
            why: "Bad.".into(),
        }]
    };
    there.told(own - 1, gone());
    assert_eq!(there.withdrawn_server("zig", "1"), None);
    there.told(own, gone());
    assert_eq!(there.withdrawn_server("zig", "1").as_deref(), Some("Bad."));
}

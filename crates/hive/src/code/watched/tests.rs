use super::super::tests::{Fixture, log_lines, wait_for};
use super::disk::Kind::{Changed, Created, Deleted};
use super::*;
use crate::code::server::Event;
use crate::plugins::manifest::language::Access;
use hive_protocol::CodeState;

/// A server's registration of every `*.fk` file.
pub(crate) const REGISTER: &str = r#"{"jsonrpc":"2.0","id":9,"method":"client/registerCapability","params":{"registrations":[{"id":"r","method":"workspace/didChangeWatchedFiles","registerOptions":{"watchers":[{"globPattern":"**/*.fk"}]}}]}}"#;

fn registration(id: &str, watchers: Value) -> Value {
    json!({"registrations": [
        {"id": "other", "method": "textDocument/formatting"},
        {"id": id, "method": METHOD, "registerOptions": {"watchers": watchers}},
    ]})
}

/// What the watchers want of `changes` in the worktree `/l/w`, a link to `/r/w`.
fn wanted(watchers: Value, changes: &[Change]) -> Vec<String> {
    let mut watches = Watches::default();
    assert_eq!(watches.register(&registration("a", watchers)), Ok(true));
    let root = (Path::new("/l/w"), Path::new("/r/w"));
    let wanted = watches.wanted(root, changes, &Steps::new(MATCHING));
    wanted.into_iter().map(|(name, _)| name.clone()).collect()
}

fn created(names: &[&str]) -> Vec<Change> {
    names.iter().map(|&n| (n.to_owned(), Created)).collect()
}

#[test]
fn a_server_is_told_of_the_files_it_registered_alone() {
    let files = created(&["a.ts", "src/b.ts", "src/c.rs", "src/deep/d.ts"]);
    let of = |glob: Value| wanted(json!([{ "globPattern": glob }]), &files);
    assert_eq!(of(json!("**/*.ts")), ["a.ts", "src/b.ts", "src/deep/d.ts"]);
    assert_eq!(of(json!("src/*")), ["src/b.ts", "src/c.rs"]);
    // A whole path, by either name of the worktree.
    assert_eq!(of(json!("/r/w/src/*.ts")), ["src/b.ts"]);
    assert_eq!(of(json!("/l/w/src/*.ts")), ["src/b.ts"]);
    assert_eq!(of(json!("/**/*.rs")), ["src/c.rs"]);
    assert!(of(json!("/x/w/**")).is_empty());
    // From a folder: above the worktree, it, in it, beside it, a workspace folder.
    let from = |uri: &str, pattern: &str| of(json!({"baseUri": uri, "pattern": pattern}));
    assert_eq!(from("file:///r", "w/*.ts"), ["a.ts"]);
    assert_eq!(from("file:///l/w", "*.ts"), ["a.ts"]);
    assert_eq!(from("file:///r/w/src", "*.ts"), ["src/b.ts"]);
    assert_eq!(
        from("file:///r/w/src", "**/*.ts"),
        ["src/b.ts", "src/deep/d.ts"]
    );
    assert!(from("file:///r/other", "**").is_empty());
    let folder = json!({"uri": "file:///r/w", "name": "w"});
    let folder = of(json!({"baseUri": folder, "pattern": "*.ts"}));
    assert_eq!(folder, ["a.ts"]);
    // Files on no disk, and what is no pattern.
    assert!(from("untitled:x", "**").is_empty());
    assert!(of(json!(3)).is_empty());
}

#[test]
fn a_server_is_told_of_the_kinds_it_registered() {
    let changes: Vec<Change> = [("a", Created), ("b", Changed), ("c", Deleted)]
        .map(|(name, kind)| (name.to_owned(), kind))
        .into();
    let of = |kind: Value| wanted(json!([{"globPattern": "*", "kind": kind}]), &changes);
    assert_eq!(of(Value::Null), ["a", "b", "c"]);
    assert_eq!(of(json!(1)), ["a"]);
    assert_eq!(of(json!(2)), ["b"]);
    assert_eq!(of(json!(4)), ["c"]);
    assert_eq!(of(json!(5)), ["a", "c"]);
}

#[test]
fn registrations_add_up_and_go_by_their_id() {
    let mut watches = Watches::default();
    let one = json!([{"globPattern": "*.a"}]);
    assert!(watches.is_empty());
    // Of other methods alone, or of nothing.
    assert_eq!(watches.register(&json!({})), Ok(false));
    let other = json!({"registrations": [{"id": "x", "method": "textDocument/hover"}]});
    assert_eq!(watches.register(&other), Ok(false));
    assert_eq!(watches.register(&registration("1", one.clone())), Ok(true));
    let two = json!([{"globPattern": "*.b"}]);
    assert_eq!(watches.register(&registration("2", two)), Ok(true));
    assert!(!watches.is_empty());
    let both = created(&["x.a", "x.b"]);
    let root = (Path::new("/w"), Path::new("/w"));
    let wanted = |watches: &Watches| {
        let wanted = watches.wanted(root, &both, &Steps::new(MATCHING));
        let names = wanted.into_iter().map(|(name, _)| name.clone());
        names.collect::<Vec<_>>()
    };
    assert_eq!(wanted(&watches), ["x.a", "x.b"]);
    let gone = |id: &str| json!({"unregisterations": [{"id": id, "method": METHOD}, {}]});
    assert!(watches.unregister(&gone("1")));
    assert_eq!(wanted(&watches), ["x.b"]);
    assert!(!watches.unregister(&gone("1")));
    assert!(!watches.unregister(&json!({})));
    // The same id again takes its place.
    assert_eq!(watches.register(&registration("2", one)), Ok(true));
    assert_eq!(wanted(&watches), ["x.a"]);
    // No pattern is nothing to watch.
    assert_eq!(watches.register(&registration("2", json!([]))), Ok(true));
    assert!(watches.is_empty());
}

#[test]
fn what_a_server_registers_is_bounded_and_refused_whole() {
    let mut watches = Watches::default();
    let many = |n: usize| json!(vec![json!({"globPattern": "*"}); n]);
    assert_eq!(
        watches.register(&registration("a", many(PATTERNS))),
        Ok(true)
    );
    let full = watches.clone();
    let too_many = Err("too many files to watch");
    assert_eq!(watches.register(&registration("b", many(1))), too_many);
    assert_eq!(
        watches.register(&registration("a", many(PATTERNS + 1))),
        too_many
    );
    assert_eq!(watches, full);
    let mut watches = Watches::default();
    let long = |n: usize| json!([{"globPattern": "a".repeat(n)}]);
    let too_long = Err("a pattern of files is too long");
    assert_eq!(
        watches.register(&registration("a", long(PATTERN_TEXT + 1))),
        too_long
    );
    let braces = json!([{"globPattern": "{a,b}".repeat(20)}]);
    assert_eq!(watches.register(&registration("a", braces)), too_long);
    let id = "i".repeat(ID_TEXT + 1);
    let id = watches.register(&registration(&id, many(1)));
    assert_eq!(id, Err("the registration's id is too long"));
    assert_eq!(watches, Watches::default());
    // Each is a name and its characters: 15 fit in what all may keep, 16 do not.
    let longs = |n: usize| json!(vec![json!({"globPattern": "a".repeat(PATTERN_TEXT)}); n]);
    assert_eq!(watches.register(&registration("a", longs(16))), too_many);
    assert_eq!(watches.register(&registration("a", longs(15))), Ok(true));
    // Ids with no pattern count too.
    let mut watches = Watches::default();
    let empty: Vec<Value> = (0..=PATTERNS)
        .map(|n| json!({"id": n.to_string(), "method": METHOD}))
        .collect();
    let some = json!({"registrations": empty[1..]});
    assert_eq!(watches.register(&some), Ok(true));
    assert_eq!(watches.register(&json!({"registrations": empty})), too_many);
    // Counted before any is looked at, whatever they are of, as are one's patterns.
    let other = vec![json!({"method": "x"}); PATTERNS + 1];
    assert_eq!(watches.register(&json!({"registrations": other})), too_many);
    let none = json!(vec![json!({}); PATTERNS + 1]);
    assert_eq!(watches.register(&registration("a", none)), too_many);
}

/// What a pattern's folder is called counts as its text does, and what it keeps is given back when
/// the same id registers again.
#[test]
fn a_patterns_folder_is_bounded_and_counted_too() {
    let from = |n: usize| {
        let uri = format!("file:///{}", "a".repeat(n - "file:///".len()));
        json!({"globPattern": {"baseUri": uri, "pattern": "*"}})
    };
    let mut watches = Watches::default();
    let one = |watches: &mut Watches, n| watches.register(&registration("a", json!([from(n)])));
    let too_long = Err("a pattern of files is too long");
    assert_eq!(one(&mut watches, PATTERN_TEXT + 1), too_long);
    let folder = json!([{"globPattern": {"baseUri": {"uri": "a".repeat(5000)}, "pattern": "*"}}]);
    assert_eq!(watches.register(&registration("a", folder)), too_long);
    assert_eq!(one(&mut watches, PATTERN_TEXT), Ok(true));
    let many = |n: usize| registration("a", json!(vec![from(PATTERN_TEXT); n]));
    let too_many = Err("too many files to watch");
    // Each its folder's name and three more; the id and one more.
    for _ in 0..3 {
        assert_eq!(watches.register(&many(16)), Ok(true));
    }
    assert_eq!(watches.register(&many(17)), too_many);
    let size = watches.0.iter().map(Watches::weight).sum::<usize>();
    assert_eq!(size, 2 + 16 * (PATTERN_TEXT - "file://".len() + 3));
    // Beside another's, there is no room for as much.
    let two = registration("b", json!([from(PATTERN_TEXT)]));
    assert_eq!(watches.register(&two), too_many);
}

/// Four patterns of 4 KB made 400 MB of text before any limit was looked at, and one message held
/// 2,048 of them: whatever is asked, reading stops at the first limit it passes.
#[test]
fn a_request_past_the_limits_is_refused_before_it_costs_anything() {
    let start = std::time::Instant::now();
    let choices = format!("{}{}", "{,}".repeat(9), "a".repeat(4000));
    let open = format!("{}{}", "{,}".repeat(9), "{".repeat(4000));
    let single = "{a}".repeat(1000);
    for pattern in [choices, open, single] {
        let mut watches = Watches::default();
        let watchers = json!(vec![json!({ "globPattern": pattern }); PATTERNS]);
        let refused = watches.register(&registration("a", watchers));
        assert_eq!(refused, Err("too many files to watch"));
        assert!(watches.is_empty());
    }
    assert!(start.elapsed() < Duration::from_secs(5));
}

/// Past its steps a server is told of every change left, whatever it registered.
#[test]
fn a_burst_that_takes_too_long_to_match_is_told_whole() {
    let mut watches = Watches::default();
    let costly = format!("{}b", "*a".repeat(500));
    let watchers = json!(vec![json!({ "globPattern": costly }); 60]);
    assert_eq!(watches.register(&registration("a", watchers)), Ok(true));
    let names: Vec<String> = (0..2000)
        .map(|n| format!("{}{n}", "a".repeat(200)))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let changes = created(&names);
    let root = (Path::new("/w"), Path::new("/w"));
    let start = std::time::Instant::now();
    let steps = Steps::new(1_000_000);
    let wanted = watches.wanted(root, &changes, &steps);
    assert!(steps.none() && start.elapsed() < Duration::from_secs(5));
    // The first were matched, and are none of its own.
    assert!(!wanted.is_empty() && wanted.len() < changes.len());
    let last = &changes[changes.len() - wanted.len()..];
    assert!(wanted.iter().copied().eq(last));
}

/// Putting a path's names together, or comparing them with a pattern's folder, takes steps too.
#[test]
fn a_long_path_is_paid_for() {
    let long = vec!["d"; 1000].join("/");
    let runs_out = |base: Option<&str>, name: &str, most: u64| {
        let mut watches = Watches::default();
        let pattern = match base {
            Some(base) => json!({"baseUri": lsp::uri(base), "pattern": "x"}),
            None => json!("x"),
        };
        let watchers = json!([{ "globPattern": pattern }]);
        assert_eq!(watches.register(&registration("a", watchers)), Ok(true));
        let steps = Steps::new(most);
        let root = (Path::new("/w"), Path::new("/w"));
        watches.wanted(root, &created(&[name]), &steps);
        steps.none()
    };
    assert!(runs_out(None, &long, 1000) && !runs_out(None, &long, 1100));
    assert!(!runs_out(None, "d", 100));
    let folder = format!("/w/{long}");
    assert!(runs_out(Some(&folder), "d", 2000) && !runs_out(Some(&folder), "d", 2100));
}

/// The files told of in the log, by their names in `w`, in order.
fn told(fixture: &Fixture) -> Vec<(String, u64)> {
    let folder = lsp::uri(&format!("{}/", fixture.worktree("w")));
    let lines = log_lines(&fixture.log()).into_iter();
    let lines = lines.filter(|l| l["method"] == METHOD);
    let changes = lines.flat_map(|l| l["params"]["changes"].as_array().cloned().unwrap());
    let changes = changes.map(|change| {
        let uri = change["uri"].as_str().unwrap().to_owned();
        let name = uri.strip_prefix(&folder).unwrap().to_owned();
        (name, change["type"].as_u64().unwrap())
    });
    changes.collect()
}

/// A fixture whose worktree `w` is a repository, and whose server, in the sandbox, registers
/// [`REGISTER`]'s.
fn fixture(modes: &[&str]) -> Fixture {
    let fixture = Fixture::plugged(Access::Read, &[]);
    let send = registers(&fixture);
    fixture.language(Access::Read, &[&[&*send], modes].concat());
    fixture
}

/// Makes `fixture`'s worktree `w` a repository; the argument that has a server register
/// [`REGISTER`]'s.
fn registers(fixture: &Fixture) -> String {
    disk::tests::repo(Path::new(&fixture.worktree("w")));
    let register = fixture.dir.path().join("register.json");
    std::fs::write(&register, REGISTER).unwrap();
    format!("send={}", register.display())
}

fn watching(fixture: &Fixture) -> usize {
    fixture.manager.state().watching.len()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_registers_files_is_told_of_their_changes() {
    let mut fixture = fixture(&["pull=1"]);
    let w = PathBuf::from(fixture.worktree("w"));
    std::fs::write(w.join(".gitignore"), "out/\n").unwrap();
    std::fs::create_dir(w.join("out")).unwrap();
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    let init = fixture.logged("initialize", 1).await;
    assert_eq!(
        init[0]["capabilities"]["workspace"]["didChangeWatchedFiles"],
        json!({"dynamicRegistration": true, "relativePatternSupport": true})
    );
    wait_for(|| watching(&fixture) == 1).await;
    let pulled = fixture.logged("textDocument/diagnostic", 1).await.len();
    std::fs::write(w.join("out/i.fk"), "x").unwrap();
    std::fs::write(w.join("c.txt"), "x").unwrap();
    std::fs::write(w.join("é b.fk"), "x").unwrap();
    let b = || lsp::uri("é b.fk").rsplit('/').next().unwrap().to_owned();
    // Written while the watch started, it is one changed.
    let came = |fixture: &Fixture| (1..=2).any(|kind| told(fixture).contains(&(b(), kind)));
    wait_for(|| came(&fixture)).await;
    // The open files' diagnostics may be others now.
    fixture.logged("textDocument/diagnostic", pulled + 1).await;
    std::fs::remove_file(w.join("é b.fk")).unwrap();
    wait_for(|| told(&fixture).contains(&(b(), 3))).await;
    let names = told(&fixture);
    assert!(names.iter().all(|(name, _)| *name == b()), "{names:?}");
    // Stopped, nothing is watched; started again, it registers again.
    fixture.settings.code.off = vec!["fake".into()];
    fixture.settings_changed();
    assert_eq!(watching(&fixture), 0);
    fixture.settings.code.off.clear();
    fixture.settings_changed();
    wait_for(|| watching(&fixture) == 1).await;
}

/// A server outside the sandbox does as before there was one: it is offered nothing of this, so one
/// that watches for itself does not stop because of it, and what it registers all the same does nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_outside_the_sandbox_is_offered_nothing_and_told_nothing() {
    let mut fixture = Fixture::new(&[]);
    let send = registers(&fixture);
    fixture.settings.code.servers[0].args.push(send);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    let asked = fixture.logged("initialize", 1).await;
    assert_eq!(
        asked[0]["capabilities"]["workspace"],
        json!({"configuration": true, "workspaceFolders": true})
    );
    assert_eq!(asked[0]["processId"], json!(std::process::id()));
    // Its registration was answered.
    let answered = || log_lines(&fixture.log()).iter().any(|l| l["id"] == 9);
    wait_for(answered).await;
    std::fs::write(PathBuf::from(fixture.worktree("w")).join("b.fk"), "x").unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(watching(&fixture), 0);
    assert!(told(&fixture).is_empty());
}

/// What a server stopped meanwhile registered is another's: nothing is watched for it.
#[tokio::test(flavor = "multi_thread")]
async fn what_an_earlier_server_registered_is_dropped() {
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    let key = (fixture.worktree("w"), "fake".to_owned());
    let now = fixture.manager.state().servers[&key].generation;
    let mut watches = Watches::default();
    let any = json!([{"globPattern": "**"}]);
    assert_eq!(watches.register(&registration("a", any)), Ok(true));
    for (generation, watched) in [(now - 1, 0), (now, 1)] {
        fixture.manager.handle(Event::Watches {
            key: key.clone(),
            generation,
            watches: Arc::new(watches.clone()),
        });
        assert_eq!(watching(&fixture), watched);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_registers_nothing_is_told_nothing() {
    let mut fixture = Fixture::plugged(Access::Read, &["asks"]);
    let w = PathBuf::from(fixture.worktree("w"));
    disk::tests::repo(&w);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    assert_eq!(watching(&fixture), 0);
    std::fs::write(w.join("b.fk"), "x").unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(told(&fixture).is_empty());
    // Nor one beside another that did, nor in another worktree.
    fixture
        .manager
        .tell(&fixture.worktree("w"), &w, &created(&["b.fk"]), 1)
        .await;
    fixture
        .manager
        .tell(&fixture.worktree("v"), &w, &created(&["b.fk"]), 1)
        .await;
    fixture.logged("initialize", 1).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(told(&fixture).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn many_changes_go_in_messages_of_a_thousand() {
    let mut fixture = fixture(&[]);
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    wait_for(|| watching(&fixture) == 1).await;
    let w = fixture.worktree("w");
    let names: Vec<String> = (0..2001).map(|n| format!("{n}.fk")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let tell = |names: &[&str], steps| {
        let (manager, w, names) = (fixture.manager.clone(), w.clone(), created(names));
        async move { manager.tell(&w, Path::new(&w), &names, steps).await }
    };
    tell(&names, MATCHING).await;
    let messages = fixture.logged(METHOD, 3).await;
    let counts = messages
        .iter()
        .map(|p| p["changes"].as_array().unwrap().len());
    assert_eq!(counts.collect::<Vec<_>>(), [1000, 1000, 1]);
    // Not one it registered: told of only where no step is left to say so.
    tell(&["a.txt"], MATCHING).await;
    tell(&["b.txt"], 1).await;
    fixture.logged(METHOD, 4).await;
    let all = told(&fixture);
    assert_eq!((all.len(), &*all[2001].0), (2002, "b.txt"));
}

/// A worktree that cannot be watched is tried again until it can, its server running on, and what
/// was written meanwhile is told of.
#[tokio::test(flavor = "multi_thread")]
async fn a_worktree_that_cannot_be_watched_is_tried_again() {
    let mut fixture = fixture(&[]);
    let tries = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = tries.clone();
    let try_again = move || count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    let file = PathBuf::from(fixture.worktree("w")).join("b.fk");
    fixture.host(|host| {
        host.tree = Box::new(move |worktree| {
            if try_again() < 3 {
                return Err(std::io::ErrorKind::NotFound.into());
            }
            std::fs::write(&file, "x")?;
            Ok((worktree.into(), None))
        });
    });
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    wait_for(|| told(&fixture).contains(&("b.fk".into(), 2))).await;
    assert_eq!(tries.load(std::sync::atomic::Ordering::SeqCst), 3);
    assert_eq!(watching(&fixture), 1);
    assert_eq!(fixture.logged("textDocument/didOpen", 1).await.len(), 1);
}

/// A start reads the whole worktree, and nothing stops one that began: however often a server
/// registers and unregisters, it has one at a time, and none more while it does so in a hurry.
#[tokio::test(flavor = "multi_thread")]
async fn registering_over_and_over_starts_one_watch_at_a_time() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    let mut fixture = Fixture::plugged(Access::Read, &[]);
    disk::tests::repo(Path::new(&fixture.worktree("w")));
    let counts: Arc<[AtomicUsize; 3]> = Arc::default();
    let counted = counts.clone();
    fixture.host(|host| {
        host.tree = Box::new(move |worktree| {
            let [starts, now, most] = &*counted;
            starts.fetch_add(1, SeqCst);
            most.fetch_max(now.fetch_add(1, SeqCst) + 1, SeqCst);
            std::thread::sleep(Duration::from_millis(300));
            now.fetch_sub(1, SeqCst);
            Ok((worktree.into(), None))
        });
    });
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    let key = (fixture.worktree("w"), "fake".to_owned());
    let generation = fixture.manager.state().servers[&key].generation;
    let mut any = Watches::default();
    let watchers = json!([{"globPattern": "**"}]);
    assert_eq!(any.register(&registration("a", watchers)), Ok(true));
    let toggle = |watches: &Watches| {
        fixture.manager.handle(Event::Watches {
            key: key.clone(),
            generation,
            watches: Arc::new(watches.clone()),
        });
    };
    for _ in 0..200 {
        toggle(&any);
        toggle(&Watches::default());
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert_eq!(watching(&fixture), 1);
    wait_for(|| counts[0].load(SeqCst) == 1 && counts[1].load(SeqCst) == 0).await;
    // Just before it is given up it is kept, and registered again it counts anew.
    let kept = super::super::Config::default().watch_kept;
    fixture.clock.advance(kept - Duration::from_millis(1));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(watching(&fixture), 1);
    toggle(&any);
    fixture.clock.advance(kept);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(watching(&fixture), 1);
    // Given up each time, a start that began still ends before the next one begins, and those
    // given up while they waited never begin.
    let since = std::time::Instant::now();
    for _ in 0..20 {
        toggle(&Watches::default());
        fixture.clock.advance(kept);
        wait_for(|| watching(&fixture) == 0).await;
        toggle(&any);
    }
    std::fs::write(Path::new(&key.0).join("b.txt"), "x").unwrap();
    wait_for(|| told(&fixture).iter().any(|(name, _)| name == "b.txt")).await;
    let [starts, _, most] = &*counts;
    assert_eq!(most.load(SeqCst), 1);
    let room = since.elapsed().as_millis() / 300;
    let starts = starts.load(SeqCst);
    assert!(starts > 1 && starts as u128 <= room + 2, "{starts}");
    assert_eq!(fixture.manager.state().turns.len(), 1);
}

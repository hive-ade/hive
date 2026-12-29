use super::super::tests::{Fixture, log_lines, wait_for};
use super::disk::Kind::{Changed, Created, Deleted};
use super::*;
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
    let wanted = watches.wanted((Path::new("/l/w"), Path::new("/r/w")), changes);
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
    assert_eq!(watches.wanted(root, &both).len(), 2);
    let gone = |id: &str| json!({"unregisterations": [{"id": id, "method": METHOD}, {}]});
    assert!(watches.unregister(&gone("1")));
    assert_eq!(watches.wanted(root, &both), [&both[1]]);
    assert!(!watches.unregister(&gone("1")));
    assert!(!watches.unregister(&json!({})));
    // The same id again takes its place.
    assert_eq!(watches.register(&registration("2", one)), Ok(true));
    assert_eq!(watches.wanted(root, &both), [&both[0]]);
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

/// A fixture whose worktree `w` is a repository, and whose server registers [`REGISTER`]'s.
fn fixture(modes: &[&str]) -> Fixture {
    let mut fixture = Fixture::new(modes);
    let w = PathBuf::from(fixture.worktree("w"));
    disk::tests::repo(&w);
    let register = fixture.dir.path().join("register.json");
    std::fs::write(&register, REGISTER).unwrap();
    let send = format!("send={}", register.display());
    fixture.settings.code.servers[0].args.push(send);
    fixture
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

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_registers_nothing_is_told_nothing() {
    let mut fixture = Fixture::new(&["asks"]);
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
        .tell(&fixture.worktree("w"), &w, &created(&["b.fk"]));
    fixture
        .manager
        .tell(&fixture.worktree("v"), &w, &created(&["b.fk"]));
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
    fixture.manager.tell(&w, Path::new(&w), &created(&names));
    let told = fixture.logged(METHOD, 3).await;
    let counts = told.iter().map(|p| p["changes"].as_array().unwrap().len());
    assert_eq!(counts.collect::<Vec<_>>(), [1000, 1000, 1]);
}

/// A worktree that cannot be watched (no repository) is not: the server runs on.
#[tokio::test(flavor = "multi_thread")]
async fn a_worktree_that_cannot_be_watched_is_left() {
    let mut fixture = fixture(&[]);
    std::fs::remove_dir_all(PathBuf::from(fixture.worktree("w")).join(".git")).unwrap();
    fixture.open("a.fk", "x");
    fixture.status(CodeState::Ready).await;
    let ended = |fixture: &Fixture| {
        let state = fixture.manager.state();
        state
            .watching
            .values()
            .any(|watching| watching.0.is_finished())
    };
    wait_for(|| ended(&fixture)).await;
    assert_eq!(fixture.logged("textDocument/didOpen", 1).await.len(), 1);
}

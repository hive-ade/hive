//! Each host call allowed and refused, at its limits (31.2g), against a service of the test's
//! own: a temporary worktree, folder of data, `PATH` and Keychain. Unix only (links, `sh`).
#![cfg(unix)]

use std::path::Path;

use hive_protocol::plugin::host::{PluginAgent, ToPlugin};

use super::*;

/// The service of a test.
struct Fake {
    /// The only worktree it follows.
    worktree: PathBuf,
    data: Option<PathBuf>,
    path: Option<OsString>,
    settings: BTreeMap<String, Json>,
    secrets: Option<Arc<dyn Secrets>>,
    told: Mutex<Vec<String>>,
}

impl Service for Fake {
    fn worktree(&self, worktree: &str) -> io::Result<PathBuf> {
        match Path::new(worktree) == self.worktree {
            true => Ok(self.worktree.clone()),
            false => Err(io::ErrorKind::NotFound.into()),
        }
    }

    fn agents(&self) -> Pending<'_, Vec<PluginAgent>> {
        Box::pin(async {
            vec![PluginAgent {
                id: "s1".into(),
                state: "working".into(),
                title: "Fix".into(),
                activity: "Edit".into(),
            }]
        })
    }

    fn notify(&self, message: String) -> Pending<'_, ()> {
        lock(&self.told).push(message);
        Box::pin(async {})
    }

    fn settings(&self, id: &str) -> BTreeMap<String, Json> {
        match id {
            "dusk" => self.settings.clone(),
            _ => BTreeMap::new(),
        }
    }

    fn data(&self) -> Option<PathBuf> {
        self.data.clone()
    }

    fn secrets(&self) -> Option<Arc<dyn Secrets>> {
        self.secrets.clone()
    }

    fn path(&self) -> Option<OsString> {
        self.path.clone()
    }

    /// No plugin's events here.
    fn code(&self, _: &str, _: &PluginEvent) -> Pending<'_, Option<(Code, u64)>> {
        Box::pin(async { None })
    }
}

/// A Keychain in memory; `broken` fails every read so, and `time` is what the last read had.
#[derive(Default)]
struct Kept {
    items: Mutex<BTreeMap<(String, String), String>>,
    broken: Option<io::ErrorKind>,
    time: Mutex<Option<Duration>>,
}

impl Secrets for Kept {
    fn get(&self, plugin: &str, key: &str, time: Duration) -> io::Result<Option<String>> {
        *lock(&self.time) = Some(time);
        if let Some(kind) = self.broken {
            return Err(io::Error::new(kind, "locked"));
        }
        let items = lock(&self.items);
        Ok(items.get(&(plugin.to_owned(), key.to_owned())).cloned())
    }

    fn set(&self, plugin: &str, key: &str, value: Option<&str>) -> io::Result<()> {
        let mut items = lock(&self.items);
        let at = (plugin.to_owned(), key.to_owned());
        match value {
            Some(value) => items.insert(at, value.to_owned()),
            None => items.remove(&at),
        };
        Ok(())
    }
}

/// A test's folders: the worktree (`worktree`), the data, a `bin` for programs.
struct Env {
    dir: tempfile::TempDir,
    fake: Arc<Fake>,
}

impl Env {
    fn new() -> Self {
        Self::with(|_| {})
    }

    fn with(change: impl FnOnce(&mut Fake)) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = canonical(dir.path()).unwrap();
        for folder in ["worktree", "data", "bin"] {
            std::fs::create_dir(root.join(folder)).unwrap();
        }
        let mut fake = Fake {
            worktree: root.join("worktree"),
            data: Some(root.join("data")),
            // The test's programs first, then the system's own.
            path: Some(format!("{}:/usr/bin:/bin", root.join("bin").display()).into()),
            settings: BTreeMap::new(),
            secrets: None,
            told: Mutex::default(),
        };
        change(&mut fake);
        let fake = Arc::new(fake);
        Self { dir, fake }
    }

    fn worktree(&self) -> &Path {
        &self.fake.worktree
    }

    fn at(&self) -> String {
        self.worktree().display().to_string()
    }

    fn write(&self, path: &str, content: &[u8]) {
        let at = self.worktree().join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, content).unwrap();
    }

    /// A program `name` in `bin` running `script` under `sh`.
    fn program(&self, name: &str, script: &str) {
        use std::os::unix::fs::PermissionsExt;
        let at = self.bin().join(name);
        std::fs::write(&at, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Where its programs are, first on its `PATH`.
    fn bin(&self) -> PathBuf {
        canonical(self.dir.path()).unwrap().join("bin")
    }

    async fn ask(&self, current: Current, call: &str, args: Json) -> Answer {
        let limits = Mutex::default();
        self.ask_with(current, &limits, call, args).await
    }

    async fn ask_with(
        &self,
        current: Current,
        limits: &Mutex<Limits>,
        call: &str,
        args: Json,
    ) -> Answer {
        let service: Arc<dyn Service> = self.fake.clone();
        answer(Some(service), Some(current), limits, (call, &args)).await
    }
}

fn setting(key: &str, kind: SettingKind) -> Setting {
    Setting {
        key: key.into(),
        label: key.into(),
        kind,
    }
}

/// The call running: Dusk's, granted `granted`, here.
fn current(granted: Permissions) -> Current {
    Current {
        id: "dusk".into(),
        name: "Dusk".into(),
        granted,
        settings: vec![
            setting("on", SettingKind::Boolean { default: true }),
            setting(
                "size",
                SettingKind::Number {
                    min: 1.0,
                    max: 10.0,
                    default: 2.0,
                },
            ),
            setting(
                "label",
                SettingKind::Text {
                    default: "d".into(),
                },
            ),
            setting(
                "mode",
                SettingKind::Choice {
                    choices: vec!["a".into(), "b".into()],
                    default: "a".into(),
                },
            ),
            setting("token", SettingKind::Secret),
        ],
        context: PluginContext::default(),
        until: Instant::now() + Duration::from_secs(20),
        deadline: Duration::from_secs(20),
    }
}

#[test]
fn a_host_call_has_at_most_its_calls_own_deadline_from_when_it_came() {
    let now = Instant::now();
    let mut current = current(Permissions::default());
    // A process's first call: 2 s, with 10 s more to compile the plugin.
    current.until = now + Duration::from_secs(12);
    current.deadline = Duration::from_secs(2);
    // Compiled in 1 s: its host calls have what is left of the 2 s from then.
    current.asked(now + Duration::from_secs(1));
    assert_eq!(current.until, now + Duration::from_secs(3));
    // A later one never gets more.
    current.asked(now + Duration::from_secs(2));
    assert_eq!(current.until, now + Duration::from_secs(3));
}

/// [`current`] in the remote space `box`.
fn remote(granted: Permissions) -> Current {
    let mut current = current(granted);
    current.context.host = Some("box".into());
    current
}

fn files() -> Permissions {
    Permissions {
        files: true,
        ..Permissions::default()
    }
}

fn process(programs: &[&str]) -> Permissions {
    Permissions {
        process: programs.iter().map(|p| (*p).to_owned()).collect(),
        ..Permissions::default()
    }
}

fn value(value: Json) -> Answer {
    Answer::Value(value)
}

fn error(text: &str) -> Answer {
    Answer::Error(text.into())
}

fn denied() -> Answer {
    error(DENIED)
}

#[tokio::test]
async fn a_call_hive_does_not_have_or_made_with_no_call_running_gets_nothing() {
    let env = Env::new();
    let limits = Mutex::default();
    for call in ["https-request", "log", "write-file", ""] {
        let answered = env.ask(current(files()), call, json!({})).await;
        assert_eq!(answered, error(UNSUPPORTED), "{call}");
    }
    let args = json!({"worktree": env.at(), "path": ""});
    let service: Arc<dyn Service> = env.fake.clone();
    let idle = answer(Some(service), None, &limits, ("list-dir", &args)).await;
    assert_eq!(idle, denied());
    let unserved = answer(None, Some(current(files())), &limits, ("list-dir", &args)).await;
    assert_eq!(unserved, denied());
    let refusals = [Refusal::Timeout, Refusal::Failed("why".into())];
    assert_eq!(refusals.map(Refusal::text), [TIMEOUT, "why"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn files_are_listed_and_read_inside_a_followed_worktree_only() {
    let env = Env::new();
    env.write("b.rs", b"fn b() {}");
    env.write("a/c.txt", b"c");
    env.write(".git/config", b"[core]");
    env.write("sub/.git", b"gitdir: x");
    env.write("caps/.GIT/config", b"[credential]");
    std::os::unix::fs::symlink(env.worktree().join("a"), env.worktree().join("link")).unwrap();
    let list = |path: &str| json!({"worktree": env.at(), "path": path});
    let listed = env.ask(current(files()), "list-dir", list("")).await;
    let expected = json!([
        {"name": "a", "folder": true},
        {"name": "b.rs", "folder": false},
        {"name": "caps", "folder": true},
        {"name": "link", "folder": false},
        {"name": "sub", "folder": true},
    ]);
    assert_eq!(listed, value(expected));
    // A `.git` at any depth, of any case, is never listed (a nested clone's holds credentials).
    for folder in ["sub", "caps"] {
        let listed = env.ask(current(files()), "list-dir", list(folder)).await;
        assert_eq!(listed, value(json!([])), "{folder}");
    }
    // Through a link that stays inside: its folder.
    let linked = env.ask(current(files()), "list-dir", list("link")).await;
    assert_eq!(linked, value(json!([{"name": "c.txt", "folder": false}])));
    let read = |path: &str| json!({"worktree": env.at(), "path": path});
    let text = env
        .ask(current(files()), "read-file", read("a/c.txt"))
        .await;
    assert_eq!(text, value(json!("c")));
    let through = env
        .ask(current(files()), "read-file", read("link/c.txt"))
        .await;
    assert_eq!(through, value(json!("c")));
    // Not granted, elsewhere, or not followed.
    let ungranted = current(Permissions::default());
    assert_eq!(
        env.ask(ungranted.clone(), "read-file", read("b.rs")).await,
        denied()
    );
    assert_eq!(
        env.ask(ungranted.clone(), "list-dir", list("")).await,
        denied()
    );
    let unsupported = error(UNSUPPORTED);
    assert_eq!(
        env.ask(remote(files()), "read-file", read("b.rs")).await,
        unsupported
    );
    assert_eq!(
        env.ask(remote(files()), "list-dir", list("")).await,
        unsupported
    );
    let elsewhere = json!({"worktree": env.dir.path().join("data"), "path": "b.rs"});
    assert_eq!(
        env.ask(current(files()), "read-file", elsewhere).await,
        denied()
    );
    let missing = json!({"path": "b.rs"});
    let needs = error(r#"it needs "worktree" as text"#);
    assert_eq!(env.ask(current(files()), "read-file", missing).await, needs);
    let missing = json!({"worktree": env.at(), "path": 1});
    let needs = error(r#"it needs "path" as text"#);
    assert_eq!(env.ask(current(files()), "list-dir", missing).await, needs);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_path_never_leads_out_of_the_worktree_or_into_git() {
    let env = Env::new();
    env.write(".git/config", b"[core]");
    env.write("ok.txt", b"ok");
    // A nested clone's, and one of another case (as on a file system that keeps it).
    env.write("nested/.git/config", b"[credential]");
    env.write("odd/.Git/config", b"[credential]");
    std::fs::write(env.dir.path().join("secret"), b"secret").unwrap();
    let wt = env.worktree();
    std::os::unix::fs::symlink(env.dir.path().join("secret"), wt.join("out")).unwrap();
    std::os::unix::fs::symlink(env.dir.path(), wt.join("up")).unwrap();
    std::os::unix::fs::symlink(wt.join(".git"), wt.join("git")).unwrap();
    let ask = |call: &'static str, path: &'static str| {
        let args = json!({"worktree": env.at(), "path": path});
        env.ask(current(files()), call, args)
    };
    for path in [
        "../secret",
        "a/../../secret",
        "/etc/hosts",
        "./ok.txt",
        "out",
        "up/secret",
        ".git/config",
        "git/config",
        ".git",
        "nested/.git/config",
        "odd/.Git/config",
        "",
    ] {
        assert_eq!(ask("read-file", path).await, denied(), "{path}");
    }
    for path in ["..", "up", ".git", "git", "/", "nested/.git", "odd/.Git"] {
        assert_eq!(ask("list-dir", path).await, denied(), "{path}");
    }
    let gone = ask("read-file", "gone.txt").await;
    assert_eq!(gone, error("gone.txt: not found"));
    let gone = ask("list-dir", "gone").await;
    assert_eq!(gone, error("gone: not found"));
    // Through a file, as if it were a folder.
    let Answer::Error(why) = ask("read-file", "ok.txt/x").await else {
        panic!("read through a file");
    };
    assert!(why.starts_with("ok.txt/x: "), "{why}");
    // Not a folder, not a file.
    let Answer::Error(why) = ask("list-dir", "ok.txt").await else {
        panic!("listed a file");
    };
    assert!(why.starts_with("ok.txt: "), "{why}");
    std::fs::create_dir(wt.join("dir")).unwrap();
    let Answer::Error(why) = ask("read-file", "dir").await else {
        panic!("read a folder");
    };
    assert!(why.starts_with("dir: "), "{why}");
    // A worktree that is no longer there.
    let fake = Fake {
        worktree: env.dir.path().join("vanished"),
        ..Arc::try_unwrap(Env::new().fake).ok().unwrap()
    };
    let gone = Env {
        dir: tempfile::tempdir().unwrap(),
        fake: Arc::new(fake),
    };
    for call in ["list-dir", "read-file"] {
        let args = json!({"worktree": gone.at(), "path": "x"});
        let Answer::Error(why) = gone.ask(current(files()), call, args).await else {
            panic!("read a worktree that is gone");
        };
        assert!(why.contains("No such file"), "{why}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_is_text_of_at_most_a_mib() {
    let env = Env::new();
    let limit = crate::file::TEXT_LIMIT as usize;
    env.write("most.txt", &vec![b'a'; limit]);
    env.write("big.txt", &vec![b'a'; limit + 1]);
    env.write("bin", &[0xff, 0xfe]);
    let read = |path: &'static str| {
        let args = json!({"worktree": env.at(), "path": path});
        env.ask(current(files()), "read-file", args)
    };
    let Answer::Value(Json::String(most)) = read("most.txt").await else {
        panic!("not read");
    };
    assert_eq!(most.len(), limit);
    assert_eq!(
        read("big.txt").await,
        error("big.txt: larger than 1048576 bytes")
    );
    assert_eq!(read("bin").await, error("bin: not text"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_lists_at_most_so_many_entries() {
    // A few, not thousands: a flood of new files starves other tests' file watches.
    let env = Env::new();
    for n in 0..4 {
        env.write(&format!("f{n}"), b"");
    }
    let Json::Array(three) = listed(env.worktree(), "", 3).unwrap() else {
        panic!("not listed");
    };
    assert_eq!(three.len(), 3);
    let names: Vec<_> = three.iter().map(|e| e["name"].as_str().unwrap()).collect();
    assert!(names.is_sorted());
    let Json::Array(all) = listed(env.worktree(), "", 4).unwrap() else {
        panic!("not listed");
    };
    assert_eq!(all.len(), 4);
    assert_eq!(ENTRY_LIMIT, 4096);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_granted_program_runs_by_name_in_a_followed_worktree() {
    let env = Env::new();
    env.program(
        "echoer",
        r#"echo "$PWD" "$@"; echo err >&2; env | cut -d= -f1 | sort -u"#,
    );
    let run = |program: &str, args: Json, cwd: &str| json!({"program": program, "args": args, "cwd": cwd});
    let granted = current(process(&["echoer"]));
    let ran = env
        .ask(
            granted.clone(),
            "run",
            run("echoer", json!(["a b", "$HOME"]), &env.at()),
        )
        .await;
    let Answer::Value(ran) = ran else {
        panic!("{ran:?}");
    };
    assert_eq!(ran["status"], json!(0));
    assert_eq!(ran["stderr"], json!("err\n"));
    let stdout = ran["stdout"].as_str().unwrap();
    let mut lines = stdout.lines();
    // Separate arguments, never a shell's: `$HOME` stays as it was given.
    assert_eq!(
        lines.next(),
        Some(format!("{} a b $HOME", env.at()).as_str())
    );
    let allowed = [
        "PATH", "HOME", "USER", "LOGNAME", "LANG", "LC_ALL", "TMPDIR", "PWD", "SHLVL", "_",
        "OLDPWD",
    ];
    for name in lines {
        assert!(allowed.contains(&name), "{name} passed on");
    }
    // Not granted, a path, elsewhere, or not followed.
    for program in ["other", "/bin/sh", "../bin/echoer"] {
        let refused = env
            .ask(granted.clone(), "run", run(program, json!([]), &env.at()))
            .await;
        assert_eq!(refused, denied(), "{program}");
    }
    let path_granted = current(process(&["bin/echoer"]));
    let refused = env
        .ask(
            path_granted.clone(),
            "run",
            run("bin/echoer", json!([]), &env.at()),
        )
        .await;
    assert_eq!(refused, denied());
    let away = env.ask(
        remote(process(&["echoer"])),
        "run",
        run("echoer", json!([]), &env.at()),
    );
    assert_eq!(away.await, error(UNSUPPORTED));
    let data = env.fake.data.as_ref().unwrap().display().to_string();
    assert_eq!(
        env.ask(granted.clone(), "run", run("echoer", json!([]), &data))
            .await,
        denied()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_programs_arguments_and_place_on_the_path_are_checked() {
    let env = Env::new();
    env.program("ok", "exit 3");
    let run = |args: Json| json!({"program": "ok", "args": args, "cwd": env.at()});
    let granted = current(process(&["ok", "gone"]));
    let exited = || value(json!({"status": 3, "stdout": "", "stderr": ""}));
    let at_limits = json!(vec!["a".repeat(ARG_LIMIT); ARGS_TOTAL / ARG_LIMIT]);
    assert_eq!(
        env.ask(granted.clone(), "run", run(at_limits)).await,
        exited()
    );
    let most = json!(vec!["a"; ARG_COUNT]);
    assert_eq!(env.ask(granted.clone(), "run", run(most)).await, exited());
    let bad = error("its arguments must be at most 256 texts of at most 4096 bytes, 131072 in all");
    let past_total = [
        vec!["a".repeat(ARG_LIMIT); ARGS_TOTAL / ARG_LIMIT],
        vec!["a".into()],
    ];
    for args in [
        json!(past_total.concat()),
        json!(vec!["a"; ARG_COUNT + 1]),
        json!(["a".repeat(ARG_LIMIT + 1)]),
        json!(["a\0b"]),
        json!([1]),
        json!("a"),
        Json::Null,
    ] {
        assert_eq!(env.ask(granted.clone(), "run", run(args)).await, bad);
    }
    let gone = json!({"program": "gone", "args": [], "cwd": env.at()});
    let not_found = error("gone is not on the login PATH");
    assert_eq!(
        env.ask(granted.clone(), "run", gone.clone()).await,
        not_found
    );
    // Only absolute folders of the path, and only programs this service may run.
    let relative = Env::with(|fake| fake.path = Some("bin".into()));
    let at = json!({"program": "ok", "args": [], "cwd": relative.at()});
    relative.program("ok", "exit 0");
    let refused = relative.ask(granted.clone(), "run", at.clone()).await;
    assert_eq!(refused, error("ok is not on the login PATH"));
    let plain = Env::new();
    std::fs::write(plain.bin().join("ok"), "x").unwrap();
    let at = json!({"program": "ok", "args": [], "cwd": plain.at()});
    let refused = plain.ask(granted.clone(), "run", at).await;
    assert_eq!(refused, error("ok is not on the login PATH"));
    let none = Env::with(|fake| fake.path = None);
    let at = json!({"program": "ok", "args": [], "cwd": none.at()});
    assert_eq!(
        none.ask(granted.clone(), "run", at).await,
        error("ok is not on the login PATH")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_past_its_time_or_output_is_ended_with_its_group() {
    let env = Env::new();
    let marker = env.dir.path().join("child-alive");
    // Its child too: it would touch the marker after a second.
    env.program(
        "slow",
        &format!("(sleep 1; touch '{}') & sleep 30", marker.display()),
    );
    env.program("loud", "yes hello");
    env.program("killed", "kill -9 $$");
    // Its output closed early, its error output still read to its end.
    env.program("closes", "exec 1>&-; sleep 0.2; echo late >&2");
    // Exactly the most, both outputs together.
    let half = OUTPUT_LIMIT / 2;
    let most =
        format!("head -c {half} /dev/zero | tr '\\0' a; head -c {half} /dev/zero | tr '\\0' b >&2");
    env.program("most", &most);
    // Done at once, but it left a child behind, out of its outputs.
    let left = env.dir.path().join("left-behind");
    let leaves = format!(
        "(sleep 1; touch '{}') >/dev/null 2>&1 & exit 0",
        left.display()
    );
    env.program("leaves", &leaves);
    let programs = ["slow", "loud", "killed", "most", "closes", "leaves"];
    let mut granted = current(process(&programs));
    granted.until = Instant::now() + Duration::from_millis(300);
    let run = |program: &str| json!({"program": program, "args": [], "cwd": env.at()});
    let started = std::time::Instant::now();
    assert_eq!(
        env.ask(granted.clone(), "run", run("slow")).await,
        error(TIMEOUT)
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(!marker.exists(), "its child outlived it");
    granted.until = Instant::now() + Duration::from_secs(20);
    let closes = env.ask(granted.clone(), "run", run("closes")).await;
    assert_eq!(
        closes,
        value(json!({"status": 0, "stdout": "", "stderr": "late\n"}))
    );
    let Answer::Value(most) = env.ask(granted.clone(), "run", run("most")).await else {
        panic!("not run");
    };
    let sizes = ["stdout", "stderr"].map(|name| most[name].as_str().unwrap().len());
    assert_eq!(sizes, [OUTPUT_LIMIT / 2; 2]);
    let loud = env.ask(granted.clone(), "run", run("loud")).await;
    assert_eq!(loud, error("it printed more than 4194304 bytes"));
    let killed = env.ask(granted.clone(), "run", run("killed")).await;
    assert_eq!(
        killed,
        value(json!({"status": null, "stdout": "", "stderr": ""}))
    );
    // Its group ends with it, whatever it left behind.
    let leaves = env.ask(granted.clone(), "run", run("leaves")).await;
    assert_eq!(
        leaves,
        value(json!({"status": 0, "stdout": "", "stderr": ""}))
    );
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(!left.exists(), "its child outlived it");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_too_large_for_a_frame_fails_instead_of_its_plugin() {
    // Text that doubles or more when escaped: control characters (six times), quotes and new
    // lines (twice), bytes that are not UTF-8 (three times, as replacement characters).
    let env = Env::new();
    let limit = crate::file::TEXT_LIMIT as usize;
    env.write("controls.txt", &vec![1; limit]);
    env.write(&format!("names/{}", "\u{1}".repeat(250)), b"");
    let half = OUTPUT_LIMIT / 2;
    let binary = format!("head -c {half} /dev/zero | tr '\\0' '\\377'");
    env.program("binary", &binary);
    let mut granted = current(process(&["binary"]));
    granted.granted.files = true;
    let ask = |call: &'static str, args: Json| env.ask(granted.clone(), call, args);
    let read = ask(
        "read-file",
        json!({"worktree": env.at(), "path": "controls.txt"}),
    )
    .await;
    let ran = ask(
        "run",
        json!({"program": "binary", "args": [], "cwd": env.at()}),
    )
    .await;
    // A folder of its most entries, each named so: as its one entry here, many times over
    // (thousands of new files would flood the other tests' file watches).
    let one = ask("list-dir", json!({"worktree": env.at(), "path": "names"})).await;
    let Answer::Value(Json::Array(one)) = one else {
        panic!("not listed");
    };
    let listed = Answer::Value(Json::Array(vec![one[0].clone(); ENTRY_LIMIT]));
    let too_large = error("its answer is larger than 4194304 bytes");
    for (n, answer) in [read, listed, ran].into_iter().enumerate() {
        assert!(matches!(answer, Answer::Value(_)), "{n}");
        let sent = super::super::host::fitted(7, answer);
        let expected = ToPlugin::Result {
            id: 7,
            answer: too_large.clone(),
        };
        assert_eq!(sent, expected, "{n}");
    }
}

#[tokio::test]
async fn with_no_place_for_data_the_store_is_not_here() {
    let env = Env::with(|fake| fake.data = None);
    let stored = env.ask(
        current(Permissions::default()),
        "storage-get",
        json!({"key": "a"}),
    );
    assert_eq!(stored.await, error(UNSUPPORTED));
    // Its events are none of the test's.
    assert!(env.fake.code("dusk", &PluginEvent::Timer).await.is_none());
}

#[tokio::test]
async fn agents_are_their_states_titles_and_activity_only() {
    let env = Env::new();
    let granted = current(Permissions {
        agents: true,
        ..Permissions::default()
    });
    let agents = env.ask(granted.clone(), "list-agents", json!({})).await;
    let expected = json!([{"id": "s1", "state": "working", "title": "Fix", "activity": "Edit"}]);
    assert_eq!(agents, value(expected));
    let ungranted = current(Permissions::default());
    assert_eq!(
        env.ask(ungranted.clone(), "list-agents", json!({})).await,
        denied()
    );
}

#[test]
fn at_most_three_notifications_go_out_in_a_minute() {
    let mut limits = Limits::default();
    let start = Instant::now();
    let later = start + Duration::from_secs(30);
    assert!(limits.notify(start));
    assert!(limits.notify(later));
    assert!(limits.notify(later));
    assert!(!limits.notify(start + NOTIFY_WINDOW - Duration::from_millis(1)));
    // A minute after the first, room for one more, and only one.
    assert!(limits.notify(start + NOTIFY_WINDOW));
    assert!(!limits.notify(start + NOTIFY_WINDOW));
}

#[test]
fn at_most_ten_writes_to_a_store_go_in_a_second() {
    let mut limits = Limits::default();
    let start = Instant::now();
    for _ in 0..STORE_RATE {
        assert!(limits.store(start));
    }
    assert!(!limits.store(start + STORE_WINDOW - Duration::from_millis(1)));
    // A second after the first ones, room for as many again, and no more.
    for _ in 0..STORE_RATE {
        assert!(limits.store(start + STORE_WINDOW));
    }
    assert!(!limits.store(start + STORE_WINDOW));
    // Notifications are counted on their own.
    assert!(limits.notify(start + STORE_WINDOW));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_flood_of_writes_to_the_store_is_refused_reads_are_not() {
    let env = Env::new();
    let none = current(Permissions::default());
    let limits = Mutex::default();
    let ask = |call: &'static str, args: Json| env.ask_with(none.clone(), &limits, call, args);
    // All but one of a second's writes made already: one more goes in.
    for _ in 1..STORE_RATE {
        assert!(lock(&limits).store(Instant::now()));
    }
    let args = json!({"key": "a", "value": "last"});
    assert_eq!(ask("storage-set", args).await, value(Json::Null));
    let past = error("at most 10 writes to its store a second");
    let set = ask("storage-set", json!({"key": "a", "value": "x"})).await;
    assert_eq!(set, past);
    let removed = ask("storage-set", json!({"key": "a", "value": null})).await;
    assert_eq!(removed, past);
    // Nothing more was written; it still reads.
    assert_eq!(
        ask("storage-get", json!({"key": "a"})).await,
        value(json!("last"))
    );
    // A write that is not one is not counted (nor refused for the rate).
    let bad = ask("storage-set", json!({"key": "", "value": "x"})).await;
    assert_eq!(
        bad,
        error("a key is 1 to 256 bytes without control characters")
    );
}

#[tokio::test]
async fn a_notification_is_clipped_cleaned_and_at_most_three_a_minute() {
    let env = Env::new();
    let granted = current(Permissions {
        notify: true,
        ..Permissions::default()
    });
    let limits = Mutex::default();
    let notify = |title: String, body: String| {
        env.ask_with(
            granted.clone(),
            &limits,
            "notify",
            json!({"title": title, "body": body}),
        )
    };
    let title = format!("  Done\u{202e}\u{200b}!{}", "t".repeat(TITLE_CHARS));
    let body = format!("line\none\u{7}{}", "b".repeat(BODY_CHARS));
    assert_eq!(notify(title, body).await, value(Json::Null));
    assert_eq!(notify("Only".into(), "  ".into()).await, value(Json::Null));
    let empty = error("a notification needs a title");
    assert_eq!(notify(" \u{200b} ".into(), "b".into()).await, empty);
    assert_eq!(
        notify("Third".into(), String::new()).await,
        value(Json::Null)
    );
    let past = error("at most 3 notifications a minute");
    assert_eq!(notify("Fourth".into(), String::new()).await, past);
    let told = lock(&env.fake.told).clone();
    let first_title: String = format!("Done  !{}", "t".repeat(TITLE_CHARS - 9));
    let first_body: String = format!("line one {}", "b".repeat(BODY_CHARS - 9));
    assert_eq!(told[0], format!("Dusk: {first_title} — {first_body}"));
    assert_eq!(told[1..], ["Dusk: Only", "Dusk: Third"]);
    let ungranted = current(Permissions::default());
    let refused = env.ask(
        ungranted.clone(),
        "notify",
        json!({"title": "t", "body": ""}),
    );
    assert_eq!(refused.await, denied());
    let missing = env
        .ask(granted.clone(), "notify", json!({"title": "t"}))
        .await;
    assert_eq!(missing, error(r#"it needs "body" as text"#));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_setting_is_the_users_value_when_it_fits_else_its_default() {
    let stored = json!({"on": false, "size": 10, "label": "mine", "mode": "b"});
    let kept = Arc::new(Kept::default());
    kept.set("dusk", "token", Some("t0k3n")).unwrap();
    let secrets: Arc<dyn Secrets> = kept.clone();
    let env = Env::with(|fake| {
        fake.settings = serde_json::from_value(stored).unwrap();
        fake.secrets = Some(secrets);
    });
    let get = |key: &str| {
        env.ask(
            current(Permissions::default()),
            "get-setting",
            json!({"key": key}),
        )
    };
    assert_eq!(get("on").await, value(json!(false)));
    assert_eq!(get("size").await, value(json!(10.0)));
    assert_eq!(get("label").await, value(json!("mine")));
    assert_eq!(get("mode").await, value(json!("b")));
    assert_eq!(get("token").await, value(json!("t0k3n")));
    assert_eq!(
        get("nope").await,
        error(r#""nope" is not one of its settings"#)
    );
    // Another plugin declaring the same settings reads its own, never Dusk's (31.2m).
    let dawn = Current {
        id: "dawn".into(),
        ..current(Permissions::default())
    };
    let get_dawn = |key: &str| env.ask(dawn.clone(), "get-setting", json!({"key": key}));
    assert_eq!(get_dawn("label").await, value(json!("d")));
    assert_eq!(get_dawn("token").await, value(Json::Null));
    kept.set("dusk", "token", None).unwrap();
    assert_eq!(get("token").await, value(Json::Null));
    // What does not fit its declared type or range reads as its default.
    let misfits = json!({"on": "yes", "size": 10.5, "label": "a\nb", "mode": "c"});
    let env = Env::with(|fake| fake.settings = serde_json::from_value(misfits).unwrap());
    let get = |key: &str| {
        env.ask(
            current(Permissions::default()),
            "get-setting",
            json!({"key": key}),
        )
    };
    assert_eq!(get("on").await, value(json!(true)));
    assert_eq!(get("size").await, value(json!(2.0)));
    assert_eq!(get("label").await, value(json!("d")));
    assert_eq!(get("mode").await, value(json!("a")));
    // No Keychain here: a secret is unsupported; one that fails says why.
    assert_eq!(get("token").await, error(UNSUPPORTED));
    let broken: Arc<dyn Secrets> = Arc::new(Kept {
        broken: Some(io::ErrorKind::Other),
        ..Kept::default()
    });
    let env = Env::with(|fake| fake.secrets = Some(broken));
    let failed = env.ask(
        current(Permissions::default()),
        "get-setting",
        json!({"key": "token"}),
    );
    assert_eq!(failed.await, error("locked"));
    // A read past the call's time (a locked keychain's prompt): a timeout. It had the call's.
    let kept = Arc::new(Kept {
        broken: Some(io::ErrorKind::TimedOut),
        ..Kept::default()
    });
    let secrets: Arc<dyn Secrets> = kept.clone();
    let env = Env::with(|fake| fake.secrets = Some(secrets));
    let late = env.ask(
        current(Permissions::default()),
        "get-setting",
        json!({"key": "token"}),
    );
    assert_eq!(late.await, error(TIMEOUT));
    let had = lock(&kept.time).unwrap();
    assert!(
        had > Duration::from_secs(15) && had <= Duration::from_secs(20),
        "{had:?}"
    );
    let low = json!({"size": 0.5});
    let env = Env::with(|fake| fake.settings = serde_json::from_value(low).unwrap());
    let size = env.ask(
        current(Permissions::default()),
        "get-setting",
        json!({"key": "size"}),
    );
    assert_eq!(size.await, value(json!(2.0)));
    assert_eq!(value_of(&SettingKind::Secret, &json!("x")), Json::Null);
}

fn value_of(kind: &SettingKind, stored: &Json) -> Json {
    super::value(kind, stored)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_store_is_the_plugins_own_file_within_its_limits() {
    use std::os::unix::fs::PermissionsExt;
    let env = Env::new();
    let none = current(Permissions::default());
    let ask = |call: &'static str, args: Json| env.ask(none.clone(), call, args);
    assert_eq!(
        ask("storage-get", json!({"key": "a"})).await,
        value(Json::Null)
    );
    let set = ask("storage-set", json!({"key": "a", "value": "1"})).await;
    assert_eq!(set, value(Json::Null));
    assert_eq!(
        ask("storage-get", json!({"key": "a"})).await,
        value(json!("1"))
    );
    let folder = env.fake.data.as_ref().unwrap().join("dusk");
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&folder), 0o700);
    assert_eq!(mode(&folder.join(STORAGE_FILE)), 0o600);
    let removed = ask("storage-set", json!({"key": "a", "value": null})).await;
    assert_eq!(removed, value(Json::Null));
    let removed = ask("storage-set", json!({"key": "a"})).await;
    assert_eq!(removed, value(Json::Null));
    assert_eq!(
        ask("storage-get", json!({"key": "a"})).await,
        value(Json::Null)
    );
    let text = ask("storage-set", json!({"key": "a", "value": 1})).await;
    assert_eq!(text, error("a value is text"));
    let bad_key = error("a key is 1 to 256 bytes without control characters");
    for key in [String::new(), "k".repeat(KEY_LIMIT + 1), "a\nb".into()] {
        assert_eq!(ask("storage-get", json!({"key": key})).await, bad_key);
    }
    let longest = ask(
        "storage-set",
        json!({"key": "k".repeat(KEY_LIMIT), "value": ""}),
    );
    assert_eq!(longest.await, value(Json::Null));
    // A key is never a path: one that looks like one is a key like any other.
    let pathlike = ask("storage-set", json!({"key": "../../x", "value": "v"})).await;
    assert_eq!(pathlike, value(Json::Null));
    assert!(!env.fake.data.as_ref().unwrap().join("x").exists());
    // 1 MiB in all.
    let past = error("its store would hold more than 1048576 bytes or 1024 keys");
    let big = "v".repeat(STORAGE_LIMIT);
    assert_eq!(
        ask("storage-set", json!({"key": "big", "value": big})).await,
        past
    );
    // As many keys as it may hold (written at once, not one save each).
    let file = folder.join(STORAGE_FILE);
    let mut store: BTreeMap<String, String> =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let held = store.len();
    store.extend((0..KEY_COUNT - held).map(|n| (format!("k{n}"), String::new())));
    std::fs::write(&file, serde_json::to_vec(&store).unwrap()).unwrap();
    let again = ask("storage-set", json!({"key": "k0", "value": "x"})).await;
    assert_eq!(again, value(Json::Null));
    let more = ask("storage-set", json!({"key": "one-more", "value": ""})).await;
    assert_eq!(more, past);
    // A store that is not one, or too large, fails; nothing is written over it.
    std::fs::write(folder.join(STORAGE_FILE), b"[1]").unwrap();
    let Answer::Error(why) = ask("storage-get", json!({"key": "a"})).await else {
        panic!("read a broken store");
    };
    assert!(why.starts_with("its store: "), "{why}");
    std::fs::write(folder.join(STORAGE_FILE), vec![b' '; STORAGE_LIMIT + 1]).unwrap();
    let Answer::Error(why) = ask("storage-get", json!({"key": "a"})).await else {
        panic!("read a store too large");
    };
    assert!(why.contains("larger than"), "{why}");
    // A store that cannot be written (its new file's place taken by a folder).
    std::fs::remove_file(folder.join(STORAGE_FILE)).unwrap();
    std::fs::create_dir(folder.join(format!("{STORAGE_FILE}.new"))).unwrap();
    let Answer::Error(why) = ask("storage-set", json!({"key": "a", "value": "1"})).await else {
        panic!("wrote over a folder");
    };
    assert!(why.starts_with("its store: "), "{why}");
    // A store whose folder cannot be made.
    std::fs::remove_dir(folder.join(format!("{STORAGE_FILE}.new"))).unwrap();
    std::fs::remove_dir(&folder).unwrap();
    std::fs::write(&folder, b"").unwrap();
    let Answer::Error(why) = ask("storage-set", json!({"key": "a", "value": "1"})).await else {
        panic!("wrote into a file");
    };
    assert!(why.starts_with("its store: "), "{why}");
    let gone = std::fs::metadata(&folder).unwrap();
    assert!(gone.is_file());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_store_holds_exactly_its_most() {
    let env = Env::new();
    let none = current(Permissions::default());
    // `{"big":"…"}`: the value and 10 bytes more.
    let set = |len: usize| {
        let args = json!({"key": "big", "value": "v".repeat(len)});
        env.ask(none.clone(), "storage-set", args)
    };
    assert_eq!(set(STORAGE_LIMIT - 10).await, value(Json::Null));
    let past = error("its store would hold more than 1048576 bytes or 1024 keys");
    assert_eq!(set(STORAGE_LIMIT - 9).await, past);
    let file = env
        .fake
        .data
        .as_ref()
        .unwrap()
        .join("dusk")
        .join(STORAGE_FILE);
    assert_eq!(std::fs::metadata(file).unwrap().len(), STORAGE_LIMIT as u64);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_that_cannot_start_or_be_read_fails() {
    let env = Env::new();
    // Found and runnable, but its interpreter is not there: the start itself fails.
    env.program("broken", "");
    let broken = env.bin().join("broken");
    std::fs::write(&broken, "#!/nonexistent/sh\n").unwrap();
    let granted = current(process(&["broken"]));
    let run = json!({"program": "broken", "args": [], "cwd": env.at()});
    let Answer::Error(why) = env.ask(granted, "run", run).await else {
        panic!("a program that cannot start ran");
    };
    assert!(why.contains("No such file"), "{why}");
    // A child whose outputs are not piped has none to read.
    let mut child = tokio::process::Command::new("/bin/sh")
        .args(["-c", "exit 0"])
        .spawn()
        .unwrap();
    let refused = outputs(&mut child).err();
    let why = Refusal::Failed("its output could not be read".into());
    assert_eq!(refused, Some(why));
    child.wait().await.unwrap();
}

#[tokio::test]
async fn a_view_is_rendered_again_only_when_it_is_one_of_the_plugins() {
    // A service with no views (the trait's own answer): none is.
    let env = Env::new();
    let asked = env.ask(
        current(Permissions::default()),
        "refresh-view",
        json!({"id": "list"}),
    );
    let none = error("\"list\" is none of its views or status items in use");
    assert_eq!(asked.await, none);
    let unnamed = env.ask(current(Permissions::default()), "refresh-view", json!({}));
    assert_eq!(unnamed.await, error("it needs \"id\" as text"));
}

use std::fs;
use std::io::Write as _;
use std::time::{Duration, SystemTime};

use hive_protocol::Worktree;
use serde::de::IntoDeserializer;
use serde_json::json;

use super::*;

/// 2026-12-27T12:00:00Z.
const NOW: u64 = 1_798_372_800_000;
const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;

/// A temporary account with its projects folder, and a followed project `shop` with the
/// worktree `fix`.
struct Lab {
    dir: tempfile::TempDir,
    top: PathBuf,
    limits: Limits,
}

impl Lab {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let top = canonical(dir.path()).unwrap();
        let lab = Self {
            dir,
            top,
            limits: Limits::default(),
        };
        fs::create_dir_all(lab.path("shop/.claude/worktrees/fix/src")).unwrap();
        fs::create_dir_all(lab.path("claude/projects")).unwrap();
        lab
    }

    fn path(&self, path: &str) -> PathBuf {
        path.split('/')
            .fold(self.top.clone(), |at, part| at.join(part))
    }

    fn text(&self, path: &str) -> String {
        self.path(path).display().to_string()
    }

    fn root(&self) -> PathBuf {
        self.path("claude/projects")
    }

    fn file(&self) -> PathBuf {
        self.path("hive/usage-history.json")
    }

    fn usage(&self) -> UsageHistory {
        UsageHistory::with_limits(self.file(), self.limits)
    }

    fn shop(&self) -> Project {
        let fix = self.text("shop/.claude/worktrees/fix");
        project(
            &self.text("shop"),
            "shop",
            &[(&self.text("shop"), "main"), (&fix, "fix")],
        )
    }

    /// The log `name` of the folder `cwd` (in the lab) in the default account.
    fn log(&self, cwd: &str, name: &str) -> PathBuf {
        let folder = self.root().join(normalized(&self.text(cwd)));
        folder.join(name)
    }

    /// The logs of the shop, as a pass lists them.
    fn listed(&self) -> Listing {
        let folders = Counted::default().folders(&[self.shop()]);
        listed(&[self.root()], &folders, &self.limits)
    }

    /// Counts the log `path` before it goes, waiting until `deadline`; whether it could.
    fn finish(&self, usage: &UsageHistory, path: &Path, deadline: Instant) -> bool {
        usage.finish(path, &[self.root()], &[self.shop()], NOW, deadline)
    }

    fn pass(&self, usage: &UsageHistory) -> Pass {
        usage.pass(&[self.root()], &[self.shop()], NOW)
    }

    /// Passes until everything is counted; how many it took.
    fn count(&self, usage: &UsageHistory) -> usize {
        let passes = (1..1000).find(|_| self.pass(usage).left == 0);
        passes.unwrap()
    }

    /// The report of the shop over the two days up to tomorrow's midnight.
    fn report(&self, usage: &UsageHistory) -> Report {
        usage.report(&[self.shop()], &DAYS, None)
    }
}

/// The midnights (UTC) around yesterday and today.
const DAYS: [u64; 3] = [NOW - 36 * HOUR, NOW - 12 * HOUR, NOW + 12 * HOUR];

/// A deadline never reached.
fn never() -> Instant {
    Instant::now() + Duration::from_secs(1000)
}

fn project(path: &str, name: &str, worktrees: &[(&str, &str)]) -> Project {
    let worktree = |&(path, name): &(&str, &str)| Worktree {
        id: path.into(),
        name: name.into(),
        path: path.into(),
        branch: None,
        main: false,
        claude: false,
        status: None,
        review_of: None,
    };
    Project {
        id: path.into(),
        name: name.into(),
        path: path.into(),
        worktrees: worktrees.iter().map(worktree).collect(),
        error: None,
        group: false,
        folder: false,
        parent: None,
        jj: false,
        trunk: None,
    }
}

/// `ms` as Claude Code writes it.
fn time(ms: u64) -> String {
    let secs = ms / 1000 % 86_400;
    let (hour, minute, second) = (secs / 3600, secs / 60 % 60, secs % 60);
    let day = match (NOW / DAY) as i64 - (ms / DAY) as i64 {
        back @ 0..=26 => format!("2026-12-{:02}", 27 - back),
        27.. => "2025-10-01".to_owned(),
        ahead => format!("2026-12-{}", 27 - ahead),
    };
    format!("{day}T{hour:02}:{minute:02}:{second:02}.123Z")
}

/// An assistant's record: its id, when, where, its model and its input, output, cache read and
/// cache written.
fn said(id: &str, ms: u64, cwd: &str, model: &str, n: [u64; 4]) -> String {
    let usage = json!({"input_tokens": n[0], "output_tokens": n[1],
        "cache_read_input_tokens": n[2], "cache_creation_input_tokens": n[3]});
    let record = json!({"type": "assistant", "timestamp": time(ms), "cwd": cwd,
        "requestId": "req", "message": {"id": id, "model": model, "usage": usage,
        "content": [{"type": "text", "text": "SECRET"}]}});
    format!("{record}\n")
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn append(path: &Path, text: &str) {
    let mut file = fs::OpenOptions::new().append(true).open(path).unwrap();
    file.write_all(text.as_bytes()).unwrap();
}

/// `path` last written `secs` before now, so logs have an order.
fn aged(path: &Path, secs: u64) {
    let file = File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(secs))
        .unwrap();
}

fn used(n: [u64; 4]) -> UsageTokens {
    tokens(&n)
}

/// What each day of the report says.
fn by_day(report: &Report) -> Vec<[u64; 4]> {
    report.days.iter().map(|day| parts(&day.tokens)).collect()
}

/// A project's name, and each worktree's name, whether it is removed, and tokens.
type Row<'a> = (&'a str, Vec<(&'a str, bool, [u64; 4])>);

fn by_place(report: &Report) -> Vec<Row<'_>> {
    let projects = report.projects.iter();
    projects
        .map(|p| {
            let worktrees = p.worktrees.iter();
            let worktrees = worktrees.map(|w| (w.name.as_str(), w.removed, parts(&w.tokens)));
            (p.name.as_str(), worktrees.collect())
        })
        .collect()
}

#[test]
fn a_times_quarter_of_an_hour_is_the_one_since_the_epoch() {
    let day = |text: &str| slot(&format!("{text}T00:00:00.000Z"));
    let days = [
        ("1970-01-01", 0),
        ("1999-12-31", 10956),
        ("2000-02-29", 11016),
        ("2000-03-01", 11017),
        ("2024-02-29", 19782),
        ("2026-12-27", 20814),
        ("2100-02-28", 47540),
        ("2100-03-01", 47541),
    ];
    for (text, days) in days {
        assert_eq!(day(text), Some(days * 96), "{text}");
    }
    assert_eq!(slot("1970-01-01T00:14:59.999Z"), Some(0));
    assert_eq!(slot("1970-01-01T00:15:00Z"), Some(1));
    assert_eq!(slot("1970-01-01T23:59:59Z"), Some(95));
    assert_eq!(slot(&time(NOW)), Some(slot_of(NOW)));
    assert_eq!(slot_of(NOW + SLOT_MS - 1), slot_of(NOW));
    assert_eq!(slot_of(NOW + SLOT_MS), slot_of(NOW) + 1);
    assert_eq!(slot_of(u64::MAX), u32::MAX / 2);
    for odd in [
        "",
        "Z",
        "2026-12-27",
        "2026-12-27T10:00:00+02:00",
        "1969-12-31T00:00:00Z",
        "2026-00-27T10:00:00Z",
        "2026-13-27T10:00:00Z",
        "2026-12-00T10:00:00Z",
        "2026-12-32T10:00:00Z",
        "2026-12-27T24:00:00Z",
        "2026-12-27T10:60:00Z",
        "2026-12-27 10:00:00Z",
        "2026/12-27T10:00:00Z",
        "2026-12/27T10:00:00Z",
        "2026-12-27T10-00:00Z",
        "2O26-12-27T10:00:00Z",
        "2026-1é-27T10:00:00Z",
    ] {
        assert_eq!(slot(odd), None, "{odd}");
    }
}

#[test]
fn tokens_are_counted_once_a_message_by_day_worktree_and_model() {
    let lab = Lab::new();
    let (shop, fix) = (lab.text("shop"), lab.text("shop/.claude/worktrees/fix/src"));
    let yesterday = NOW - DAY;
    // A message's blocks repeat its usage, which grows; two requests are two messages.
    let first = said("a", yesterday, &shop, "claude-opus-5-5", [3, 1, 100, 10]);
    let whole = said(
        "a",
        yesterday + 1000,
        &shop,
        "claude-opus-5-5",
        [3, 50, 100, 10],
    );
    let synthetic = said("x", NOW, &shop, "<synthetic>", [0; 4]);
    let lines = [
        first.as_str(),
        &whole,
        &synthetic,
        "{\"type\":\"user\",\"message\":{\"content\":\"hi\"}}\n",
        "{\"type\":\"system\",\"message\":\"text\"}\n",
        "not json\n\n",
        &said("b", NOW, &shop, "claude-sonnet-5", [5, 5, 0, 0]),
    ];
    write(&lab.log("shop", "s1.jsonl"), &lines.concat());
    // A worktree's session, its log in the worktree's own folder, and its subagents' logs.
    let logs = "shop/.claude/worktrees/fix";
    let other = said("c", NOW, &fix, "claude-opus-5-5", [1, 2, 3, 4]);
    write(&lab.log(logs, "s2.jsonl"), &other);
    let sub = said("d", NOW, &fix, "claude-haiku-4-5", [10, 20, 30, 40]);
    let sub = sub.replace("\"type\"", "\"isSidechain\":true,\"type\"");
    write(&lab.log(logs, "s2/subagents/agent-1.jsonl"), &sub);
    let deep = said("e", NOW, &fix, "", [0, 0, 0, 1000]);
    write(&lab.log(logs, "s2/subagents/more/agent-2.jsonl"), &deep);
    let elsewhere = lab.log(logs, "s2/tool-results/x.jsonl");
    write(&elsewhere, &said("f", NOW, &fix, "m", [7; 4]));
    let usage = lab.usage();
    let size = |path: PathBuf| fs::metadata(path).unwrap().len();
    let read = [
        lab.log("shop", "s1.jsonl"),
        lab.log(logs, "s2.jsonl"),
        lab.log(logs, "s2/subagents/agent-1.jsonl"),
        lab.log(logs, "s2/subagents/more/agent-2.jsonl"),
    ];
    let all = Pass {
        read: read.map(size).iter().sum(),
        left: 0,
        error: None,
    };
    assert_eq!(lab.pass(&usage), all);
    let report = lab.report(&usage);
    assert_eq!(by_day(&report), [[3, 50, 100, 10], [16, 27, 33, 1044]]);
    assert_eq!(report.days[0].from_ms, DAYS[0]);
    let rows = [
        ("fix", false, [11, 22, 33, 1044]),
        ("main", false, [8, 55, 100, 10]),
    ];
    assert_eq!(by_place(&report), [("shop", rows.to_vec())]);
    let shop = &report.projects[0];
    assert_eq!(shop.tokens, used([19, 77, 133, 1054]));
    let model = |name: Option<&str>, n| UsageModel {
        model: name.map(str::to_owned),
        tokens: used(n),
    };
    let models = [
        model(Some("claude-opus-5-5"), [4, 52, 103, 14]),
        model(Some("claude-haiku-4-5"), [10, 20, 30, 40]),
        model(Some("claude-sonnet-5"), [5, 5, 0, 0]),
        model(None, [0, 0, 0, 1000]),
    ];
    assert_eq!(shop.models, models);
    assert_eq!(
        shop.worktrees[0].models,
        [models_of_fix(), vec![model(None, [0, 0, 0, 1000])]].concat()
    );
    // Nothing gained: nothing read, nor written.
    let before = fs::metadata(lab.file()).unwrap().modified().unwrap();
    assert_eq!(lab.pass(&usage), Pass::default());
    assert_eq!(
        fs::metadata(lab.file()).unwrap().modified().unwrap(),
        before
    );
    // Kept across a restart, privately, without a word of the conversations.
    assert_eq!(lab.report(&lab.usage()), report);
    let kept = fs::read_to_string(lab.file()).unwrap();
    assert!(!kept.contains("SECRET"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(lab.file()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

fn models_of_fix() -> Vec<UsageModel> {
    let model = |name: &str, n| UsageModel {
        model: Some(name.into()),
        tokens: used(n),
    };
    vec![
        model("claude-haiku-4-5", [10, 20, 30, 40]),
        model("claude-opus-5-5", [1, 2, 3, 4]),
    ]
}

#[test]
fn a_day_begins_and_ends_where_the_app_says() {
    let lab = Lab::new();
    let shop = lab.text("shop");
    let lines = [
        said("a", DAYS[0] - SLOT_MS, &shop, "m", [1, 0, 0, 0]),
        said("b", DAYS[0], &shop, "m", [10, 0, 0, 0]),
        said("c", DAYS[1] - SLOT_MS, &shop, "m", [100, 0, 0, 0]),
        said("d", DAYS[1], &shop, "m", [1000, 0, 0, 0]),
    ];
    write(&lab.log("shop", "s.jsonl"), &lines.concat());
    let usage = lab.usage();
    lab.count(&usage);
    let report = lab.report(&usage);
    assert_eq!(by_day(&report), [[110, 0, 0, 0], [1000, 0, 0, 0]]);
    // The last day's end is not in it.
    let one = usage.report(&[lab.shop()], &DAYS[..2], None);
    assert_eq!(by_day(&one), [[110, 0, 0, 0]]);
    assert_eq!(
        by_place(&one),
        [("shop", vec![("main", false, [110, 0, 0, 0])])]
    );
    // No days, no project followed any more: nothing.
    let none = usage.report(&[lab.shop()], &[], None);
    assert_eq!((none.days, none.projects), (vec![], vec![]));
    assert_eq!(none.missing_ms, None);
    let left = usage.report(&[], &DAYS, None);
    assert_eq!((by_day(&left), left.projects), (vec![[0; 4]; 2], vec![]));
}

/// A small deterministic generator (no `proptest` in the workspace).
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % n
    }
}

/// The whole text of three generated logs: messages of growing usage, some said in two logs
/// (a fork), among other lines, some too long to read.
fn conversations(lab: &Lab, rng: &mut Rng) -> [String; 3] {
    let folders = ["shop", "shop/.claude/worktrees/fix"].map(|f| lab.text(f));
    let mut logs = [String::new(), String::new(), String::new()];
    for n in 0..12 {
        let (id, first) = (format!("m{n}"), rng.below(3));
        let ms = NOW - (rng.below(40) as u64) * HOUR;
        let cwd = &folders[first % 2];
        let counts = [0; 4].map(|_: u64| rng.below(1000) as u64);
        let blocks = 1 + rng.below(3);
        let mut text = String::new();
        for block in 1..=blocks {
            let grown = [counts[0], counts[1] * block as u64, counts[2], counts[3]];
            let at = ms + block as u64 * 400_000;
            text += &said(&id, at.min(NOW), cwd, ["m", "n"][n % 2], grown);
            text += ["", "{\"type\":\"user\"}\n", "half {\n"][rng.below(3)];
        }
        if rng.below(4) == 0 {
            let long = "x".repeat(500 + rng.below(1500));
            text += &format!("{{\"type\":\"user\",\"text\":\"{long}\"}}\n");
        }
        logs[first] += &text;
        // The fork says it again, all of it or its first block only.
        let whole = rng.below(2) == 0;
        let copy = text.split_inclusive('\n').take(if whole { 99 } else { 1 });
        logs[(first + 1) % 3] += &copy.collect::<String>();
    }
    logs
}

#[test]
fn any_split_of_reads_crash_truncation_or_copy_gives_the_total_of_one_clean_read() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for round in 0..40 {
        let mut lab = Lab::new();
        lab.limits.line = 1000;
        let logs = conversations(&lab, &mut rng);
        let names = ["a.jsonl", "b.jsonl", "c/subagents/d.jsonl"];
        for (name, text) in names.iter().zip(&logs) {
            write(&lab.log("shop", name), text);
        }
        let clean = lab.usage();
        assert_eq!(lab.count(&clean), 1);
        let clean = lab.report(&clean);
        assert_ne!(clean.projects, []);

        // The same logs growing by any number of bytes, read a little at a time.
        let mut lab = Lab {
            dir: lab.dir,
            top: lab.top,
            limits: lab.limits,
        };
        fs::remove_dir_all(lab.path("hive")).unwrap();
        lab.limits.pass = 1 + rng.below(3000) as u64;
        let mut usage = lab.usage();
        let mut grown = [0; 3];
        for name in names {
            write(&lab.log("shop", name), "");
        }
        let mut kept = None;
        while grown != logs.each_ref().map(String::len) {
            let at = rng.below(3);
            let path = lab.log("shop", names[at]);
            let more = (grown[at] + rng.below(1200)).min(logs[at].len());
            append(&path, &logs[at][grown[at]..more]);
            grown[at] = more;
            match rng.below(9) {
                0 => drop(lab.pass(&usage)),
                1 => drop(lab.count(&usage)),
                // A crash: what was not written is not known.
                2 | 8 => usage = lab.usage(),
                // The file as it was some time before (a restored backup).
                3 => kept = fs::read(lab.file()).ok(),
                4 => {
                    if let Some(kept) = kept.take() {
                        fs::write(lab.file(), kept).unwrap();
                        usage = lab.usage();
                    }
                }
                // Cut, then written again (`/rewind`, a restored log).
                5 => {
                    fs::write(&path, &logs[at][..rng.below(more + 1)]).unwrap();
                    lab.pass(&usage);
                    fs::write(&path, &logs[at][..more]).unwrap();
                }
                // Copied, rotated.
                6 => drop(fs::copy(&path, lab.log("shop", "copy.jsonl")).unwrap()),
                7 => {
                    let old = lab.log("shop", "old.jsonl");
                    fs::rename(&path, old).unwrap();
                    fs::write(&path, &logs[at][..more]).unwrap();
                }
                _ => {}
            }
        }
        lab.count(&usage);
        assert_eq!(by_day(&lab.report(&usage)), by_day(&clean), "{round}");
        // The logs gone, what they said stays, counted no more.
        fs::remove_dir_all(lab.root()).unwrap();
        assert_eq!(lab.pass(&usage), Pass::default());
        assert_eq!(by_day(&lab.report(&lab.usage())), by_day(&clean));
        assert!(!fs::read_to_string(lab.file()).unwrap().contains(".jsonl"));
    }
}

#[test]
fn a_pass_reads_so_much_the_newest_logs_first() {
    let mut lab = Lab::new();
    let shop = lab.text("shop");
    let line = |id: &str, n| said(id, NOW, &shop, "m", [n, 0, 0, 0]);
    let (old, new) = (lab.log("shop", "a.jsonl"), lab.log("shop", "b.jsonl"));
    write(&old, &(line("a", 1) + &line("b", 10)));
    aged(&old, 60);
    write(&new, &line("c", 100));
    let size = line("a", 1).len() as u64;
    lab.limits.pass = size;
    let usage = lab.usage();
    let sizes = |n: u64| fs::metadata(&old).unwrap().len() * n;
    let first = lab.pass(&usage);
    assert_eq!(first.left, sizes(1));
    assert_eq!(by_day(&lab.report(&usage))[1][0], 100);
    // One more byte lets another line in: a line is never cut.
    let second = lab.pass(&usage);
    assert_eq!((second.read, second.left), (size, sizes(1) - size));
    assert_eq!(by_day(&lab.report(&usage))[1][0], 101);
    let last = lab.pass(&usage);
    assert_eq!((last.read, last.left), (sizes(1) - size, 0));
    assert_eq!(by_day(&lab.report(&usage))[1][0], 111);
    // What was added, and no more.
    append(&new, &line("d", 1000));
    let added = lab.pass(&usage);
    assert_eq!((added.read, added.left), (line("d", 1000).len() as u64, 0));
    assert_eq!(by_day(&lab.report(&usage))[1][0], 1111);
}

#[test]
fn a_log_is_untrusted() {
    let mut lab = Lab::new();
    lab.limits.line = 1000;
    let shop = lab.text("shop");
    let line = |id: &str, n: [u64; 4]| said(id, NOW, &shop, "m", n);
    let long = |size: usize| {
        let line = line("long", [500, 0, 0, 0]);
        let pad = "y".repeat(size - line.len() - "SECRET".len() + "SECRET".len());
        line.replace("SECRET", &format!("SECRET{pad}"))
    };
    assert_eq!((long(1000).len(), long(1001).len()), (1000, 1001));
    let odd = json!({"type": "assistant", "timestamp": time(NOW), "cwd": 7, "requestId": [],
        "message": {"id": 5, "model": {}, "usage": {"input_tokens": -1, "output_tokens": "9",
        "cache_read_input_tokens": 1.5, "cache_creation_input_tokens": 1}}});
    let tomorrow = NOW + DAY;
    let lines = [
        // Absurd counts are none, the largest is one.
        line("a", [TOKEN_LIMIT + 1, u64::MAX, TOKEN_LIMIT, 2]),
        // A time to come, none at all, no usage, no message.
        said("b", tomorrow, &shop, "m", [40; 4]),
        line("c", [40; 4]).replace("timestamp", "when"),
        "{\"type\":\"assistant\",\"message\":{\"id\":\"d\"}}\n".to_owned(),
        "{\"type\":\"assistant\"}\n".to_owned(),
        long(1001),
        // The end of a line too long is no line of its own.
        "z".repeat(1000) + &line("e", [40; 4]),
        // In no folder that can be told: not of the shop.
        format!("{odd}\n"),
        said("f", NOW, "/bad\u{1b}[31m", "m", [40; 4]),
        said("g", NOW, &format!("/{}", "d".repeat(400)), "m", [40; 4]),
        // Two of no id are two only when they differ.
        line("", [0, 1, 0, 0]),
        line("", [0, 1, 0, 0]),
        line("", [0, 2, 0, 0]),
        // Up to a quarter of an hour of clocks that differ.
        said("h", NOW + SLOT_MS, &shop, "m", [0, 10, 0, 0]),
        said("i", NOW + 2 * SLOT_MS, &shop, "m", [40; 4]),
        // Still being written.
        line("j", [40; 4]).trim_end().to_owned(),
    ];
    let log = lab.log("shop", "s.jsonl");
    write(&log, &lines.concat());
    // What is no log, or not a real one.
    let secret = lab.path("secret.jsonl");
    write(&secret, &line("k", [40; 4]));
    write(&lab.log("shop", "notes.txt"), &line("l", [40; 4]));
    write(&lab.log("other", "s.jsonl"), &line("m", [40; 4]));
    let deep = "s/subagents/1/2/3/4/5/deep.jsonl";
    write(&lab.log("shop", deep), &line("n", [40; 4]));
    write(
        &lab.log("shop", "s/subagents/1/2/3/4/in.jsonl"),
        &line("o", [0, 100, 0, 0]),
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(&secret, lab.log("shop", "link.jsonl")).unwrap();
        fs::create_dir_all(lab.path("away/subagents")).unwrap();
        write(&lab.path("away/subagents/x.jsonl"), &line("p", [40; 4]));
        fs::create_dir_all(lab.log("shop", "t")).unwrap();
        symlink(lab.path("away/subagents"), lab.log("shop", "t/subagents")).unwrap();
        symlink(lab.path("away"), lab.log("shop", "u")).unwrap();
        let folder = lab.root().join(normalized(&shop) + "-linked");
        symlink(lab.path("away/subagents"), folder).unwrap();
        let fifo = lab.log("shop", "fifo.jsonl");
        nix::unistd::mkfifo(&fifo, nix::sys::stat::Mode::S_IRWXU).unwrap();
    }
    let usage = lab.usage();
    lab.count(&usage);
    let report = lab.report(&usage);
    assert_eq!(by_day(&report)[1], [0, 113, TOKEN_LIMIT, 2]);
    // A log swapped for a link after it was listed is not read.
    #[cfg(unix)]
    {
        let mut logs = lab.listed().logs;
        logs.retain(|l| l.path.ends_with("s.jsonl"));
        fs::remove_file(&log).unwrap();
        std::os::unix::fs::symlink(&secret, &log).unwrap();
        let mut counted = Counted::default();
        let projects = [lab.shop()];
        let mut reading = Reading::new(&mut counted, &projects, lab.limits, NOW);
        let error = reading.log(&logs[0], 1000).unwrap_err();
        let begin = format!(
            "Some session logs are not counted: cannot read {}: ",
            log.display()
        );
        assert!(error.starts_with(&begin), "{error}");
        assert!(counted.messages.is_empty());
    }
}

#[test]
fn a_line_as_long_as_the_most_is_read() {
    let mut lab = Lab::new();
    let line = said("a", NOW, &lab.text("shop"), "m", [1, 0, 0, 0]);
    lab.limits.line = line.len() as u64;
    write(&lab.log("shop", "s.jsonl"), &line);
    let usage = lab.usage();
    lab.count(&usage);
    let report = lab.report(&usage);
    assert_eq!((by_day(&report)[1][0], report.missing_ms), (1, None));
}

#[test]
fn an_assistants_line_too_long_to_read_is_said_to_be_missing() {
    let missing = |line: &str| {
        let mut lab = Lab::new();
        lab.limits.line = 100;
        write(&lab.log("shop", "s.jsonl"), line);
        let usage = lab.usage();
        lab.count(&usage);
        // Once, and after a restart.
        let report = lab.report(&lab.usage());
        assert_eq!(lab.report(&usage), report);
        report.missing_ms
    };
    let long = "y".repeat(200);
    let line = |first: &str, last: &str| format!("{{{first}\"text\":\"{long}\"{last}}}\n");
    let kind = "\"type\":\"assistant\"";
    assert_eq!(missing(&line(&format!("{kind},"), "")), Some(NOW));
    assert_eq!(missing(&line("", &format!(",{kind}"))), Some(NOW));
    assert_eq!(missing(&line("\"type\":\"user\",", "")), None);
    // A text that only quotes one.
    let quoted = kind.replace('"', "\\\"");
    assert_eq!(missing(&line(&format!("\"a\":\"{quoted}\","), "")), None);
}

#[test]
fn a_field_keeps_a_string_or_a_whole_number_only() {
    let read = |json: &str| serde_json::from_str::<Plain>(json).unwrap();
    assert_eq!(read("\"a\\n\""), Plain::Text("a\n".into()));
    assert_eq!(read("7"), Plain::Number(7));
    let record: Record = serde_json::from_str("{}").unwrap();
    assert_eq!((record.kind, record.cwd), (Plain::Missing, Plain::Missing));
    for other in ["-1", "1.5", "true", "null", "[0, [1]]", "{\"a\": [1]}"] {
        assert_eq!(read(other), Plain::Other, "{other}");
    }
    let bytes = Plain::deserialize(b"x".as_slice().into_deserializer());
    let error: serde::de::value::Error = bytes.unwrap_err();
    assert!(
        error.to_string().ends_with("expected a JSON value"),
        "{error}"
    );
}

#[test]
fn a_messages_time_is_its_first_records() {
    let lab = Lab::new();
    let shop = lab.text("shop");
    let line = |ms: u64, n| said("a", ms, &shop, "m", [n, 0, 0, 0]);
    let log = lab.log("shop", "s.jsonl");
    write(&log, &(line(DAYS[1], 1) + &line(DAYS[1] - SLOT_MS, 2)));
    let usage = lab.usage();
    lab.count(&usage);
    assert_eq!(by_day(&lab.report(&usage)), [[2, 0, 0, 0], [0; 4]]);
}

#[test]
fn a_removed_worktrees_tokens_stay_under_its_project() {
    let lab = Lab::new();
    let line = |id: &str, cwd: &str, n| said(id, NOW, cwd, "m", [n, 0, 0, 0]);
    let far = lab.text("far");
    fs::create_dir_all(lab.path("far/src")).unwrap();
    let mut shop = lab.shop();
    shop.worktrees
        .extend(project("", "", &[(&far, "far")]).worktrees);
    write(&lab.log("far", "s.jsonl"), &line("a", &far, 1));
    let usage = lab.usage();
    usage.pass(&[lab.root()], &[shop], NOW);
    // Gone, one of them seen before; a folder of each no longer there is still in it.
    for gone in ["far", "shop/.claude/worktrees/fix"] {
        fs::remove_dir_all(lab.path(gone)).unwrap();
    }
    let mut shop = lab.shop();
    shop.worktrees.truncate(1);
    // A group is no project of Claude's worktrees; the shop is in it.
    let mut group = project(&lab.text(""), "all", &[]);
    group.group = true;
    let shop = [group, shop];
    let lines = [
        line("b", &lab.text("far/src"), 10),
        line("c", &lab.text("shop/.claude/worktrees/fix/src"), 100),
        line("d", &lab.text("shop/gone/deeper"), 1000),
        line("e", &lab.text("shop/.claude/worktrees"), 10_000),
        // Up and out of it, and never in it.
        line("f", &lab.text("shop/../else"), 7),
        line("g", &lab.text("shop-two/x"), 7),
        line("h", "relative", 7),
    ];
    write(&lab.log("shop", "s.jsonl"), &lines.concat());
    usage.pass(&[lab.root()], &shop, NOW);
    let report = usage.report(&shop, &DAYS, None);
    let rows = vec![
        ("main", false, [11_000, 0, 0, 0]),
        ("fix", true, [100, 0, 0, 0]),
        ("far", true, [11, 0, 0, 0]),
    ];
    assert_eq!(by_place(&report), [("shop", rows)]);
    assert_eq!(report.projects[0].worktrees[2].path, far);
    // Never counted before it was gone, its own log is still looked for.
    append(&lab.log("far", "s.jsonl"), &line("late", &far, 100_000));
    usage.pass(&[lab.root()], &shop, NOW);
    let report = usage.report(&shop, &DAYS, None);
    let used = &report.projects[0].worktrees[0];
    assert_eq!((&*used.name, used.tokens.input), ("far", 100_011));
    // Followed since: what was in no project then is in one now.
    let two = project(
        &lab.text("shop-two"),
        "two",
        &[(&lab.text("shop-two"), "main")],
    );
    let report = usage.report(&[two], &DAYS, None);
    assert_eq!(
        by_place(&report),
        [("two", vec![("main", false, [7, 0, 0, 0])])]
    );
}

#[test]
fn an_account_is_its_projects_folder() {
    let lab = Lab::new();
    let shop = lab.text("shop");
    let work = lab.path("work/projects");
    let log = |root: &Path| root.join(normalized(&shop)).join("s.jsonl");
    write(&log(&lab.root()), &said("a", NOW, &shop, "m", [1, 0, 0, 0]));
    write(&log(&work), &said("b", NOW, &shop, "m", [10, 0, 0, 0]));
    // A folder that is not there holds nothing; one that cannot be read is said, once.
    let (missing, file) = (lab.path("none"), lab.path("file"));
    write(&file, "");
    let roots = [
        missing,
        file.clone(),
        lab.root(),
        file.clone(),
        work.clone(),
    ];
    let usage = lab.usage();
    let pass = usage.pass(&roots, &[lab.shop()], NOW);
    let error = pass.error.unwrap();
    assert!(
        error.starts_with(&uncounted(format!("cannot read {}: ", file.display()))),
        "{error}"
    );
    let of = |root: Option<&Path>| {
        let report = usage.report(&[lab.shop()], &DAYS, root);
        assert_eq!(by_day(&report)[1], parts(&report.projects[0].tokens));
        by_day(&report)[1][0]
    };
    assert_eq!(
        (of(Some(&lab.root())), of(Some(&work)), of(None)),
        (1, 10, 11)
    );
    let nobody = usage.report(&[lab.shop()], &DAYS, Some(Path::new("/nobody")));
    assert_eq!(nobody.projects, []);
}

#[test]
fn a_log_is_counted_to_its_end_before_it_goes() {
    let mut lab = Lab::new();
    lab.limits.pass = 1;
    let shop = lab.text("shop");
    let line = |id: &str, n| said(id, NOW, &shop, "m", [n, 0, 0, 0]);
    let log = lab.log("shop", "s.jsonl");
    write(&log, &(line("a", 1) + &line("b", 10)));
    write(&lab.log("shop", "s/subagents/x.jsonl"), &line("c", 100));
    write(&lab.log("shop", "other.jsonl"), &line("d", 1000));
    let usage = lab.usage();
    // Outside every projects folder: nothing.
    assert!(lab.finish(&usage, &lab.path("shop/s.jsonl"), never()));
    assert!(!lab.file().exists());
    // With no time for it, it is not counted, and whoever deletes it says so.
    assert!(!lab.finish(&usage, &log, Instant::now()));
    assert_eq!(by_day(&lab.report(&usage))[1][0], 0);
    assert!(lab.finish(&usage, &log, never()));
    assert_eq!(by_day(&lab.report(&lab.usage()))[1][0], 111);
    assert_eq!(lab.report(&usage).missing_ms, None);
    usage.lose(NOW);
    usage.lose(NOW - DAY);
    assert_eq!(lab.report(&usage).missing_ms, Some(NOW));
    // Nothing more to count: nothing is written.
    lab.count(&usage);
    let before = fs::metadata(lab.file()).unwrap().modified().unwrap();
    assert!(lab.finish(&usage, &log, never()));
    assert_eq!(
        fs::metadata(lab.file()).unwrap().modified().unwrap(),
        before
    );
    // One that cannot be kept is only a warning; it is said, and kept once it can be.
    fs::remove_dir_all(lab.path("hive")).unwrap();
    write(&lab.path("hive"), "");
    append(&log, &line("e", 5));
    assert!(lab.finish(&usage, &log, never()));
    fs::remove_file(&log).unwrap();
    assert_eq!(by_day(&lab.report(&usage))[1][0], 1116);
    let error = lab.pass(&usage).error.unwrap();
    assert!(
        error.starts_with("Cannot keep the usage counted: "),
        "{error}"
    );
    fs::remove_file(lab.path("hive")).unwrap();
    assert_eq!(lab.pass(&usage).error, None);
    assert_eq!(by_day(&lab.report(&lab.usage()))[1][0], 1116);
}

#[test]
fn a_log_of_many_slices_is_counted_before_it_goes() {
    let lab = Lab::new();
    let shop = lab.text("shop");
    let log = lab.log("shop", "s.jsonl");
    let blank = format!("{}\n", " ".repeat(1 << 20));
    let last = said("a", NOW, &shop, "m", [1, 0, 0, 0]);
    write(&log, &(blank.repeat(33) + &last));
    let usage = lab.usage();
    assert!(lab.finish(&usage, &log, never()));
    assert_eq!(by_day(&lab.report(&usage))[1][0], 1);
}

#[test]
fn what_goes_does_not_wait_for_a_count_going_on() {
    let lab = Lab::new();
    let shop = lab.text("shop");
    let log = lab.log("shop", "s.jsonl");
    write(&log, &said("a", NOW, &shop, "m", [1, 0, 0, 0]));
    let usage = lab.usage();
    let soon = || Instant::now() + Duration::from_millis(50);
    {
        let _counting = usage.counted();
        assert!(!lab.finish(&usage, &log, soon()));
        let deadline = soon();
        usage.leave(&shop, &[lab.root()], &[lab.shop()], NOW, deadline);
        assert!(Instant::now() >= deadline);
    }
    // The worktree could not be kept as known: what it used may be lost.
    assert_eq!(lab.report(&usage).missing_ms, Some(NOW));
    // It waits for one that ends in time.
    std::thread::scope(|scope| {
        let counting = usage.counted();
        let finishing = scope.spawn(|| lab.finish(&usage, &log, never()));
        std::thread::sleep(Duration::from_millis(50));
        drop(counting);
        assert!(finishing.join().unwrap());
    });
    // One that panicked holds nobody.
    let panicked = std::thread::scope(|scope| {
        let count = scope.spawn(|| {
            let _counting = usage.counted();
            panic!("counting");
        });
        count.join().is_err()
    });
    assert!(panicked && lab.finish(&usage, &log, never()));
    assert_eq!(by_day(&lab.report(&usage))[1][0], 1);
}

#[test]
fn a_worktree_never_counted_is_before_it_goes() {
    let lab = Lab::new();
    let far = lab.text("far");
    fs::create_dir_all(lab.path("far")).unwrap();
    let line = |id: &str, n| said(id, NOW, &far, "m", [n, 0, 0, 0]);
    write(&lab.log("far", "s.jsonl"), &line("a", 1));
    write(&lab.log("shop", "s.jsonl"), &line("b", 10));
    let mut with = lab.shop();
    let more = project("", "", &[(&far, "far")]).worktrees;
    with.worktrees.extend(more);
    let usage = lab.usage();
    usage.leave(&far, &[lab.root()], &[with.clone()], NOW, never());
    // Its own logs only.
    assert_eq!(by_day(&lab.report(&usage))[1][0], 1);
    // With no time for it, it is known: its logs are counted once it is gone.
    let late = Lab::new();
    let other = late.text("far");
    write(
        &late.log("far", "s.jsonl"),
        &said("a", NOW, &other, "m", [1, 0, 0, 0]),
    );
    let mut with = late.shop();
    with.worktrees
        .extend(project("", "", &[(&other, "far")]).worktrees);
    let usage = late.usage();
    usage.leave(&other, &[late.root()], &[with], NOW, Instant::now());
    assert_eq!(by_day(&late.report(&usage))[1][0], 0);
    late.count(&usage);
    let report = late.report(&usage);
    assert_eq!(
        by_place(&report),
        [("shop", vec![("far", true, [1, 0, 0, 0])])]
    );
    assert_eq!(report.missing_ms, None);
}

#[test]
fn a_worktree_gone_is_known_as_long_as_its_tokens() {
    let limits = Limits {
        places: 2,
        ..Limits::default()
    };
    let now = slot_of(NOW);
    let of = |paths: &[&str]| {
        let worktrees: Vec<_> = paths.iter().map(|p| (*p, *p)).collect();
        [project("/shop", "shop", &worktrees)]
    };
    let mut counted = Counted::default();
    let known = |counted: &Counted| -> Vec<(String, u32)> {
        let known = counted.worktrees.iter();
        known.map(|(id, (_, gone))| (id.clone(), *gone)).collect()
    };
    let is = |id: &str, gone: u32| (id.to_owned(), gone);
    counted.meet(&of(&["/a", "/b"]), now, &limits);
    assert!(std::mem::take(&mut counted.unsaved));
    counted.meet(&of(&["/a", "/b"]), now + 1, &limits);
    assert!(!counted.unsaved);
    counted.meet(&of(&["/a"]), now + 2, &limits);
    counted.meet(&of(&["/a"]), now + 3, &limits);
    assert_eq!(known(&counted), [is("/a", 0), is("/b", now + 2)]);
    // Its logs are looked for while its project is followed.
    assert_eq!(counted.folders(&of(&[])), ["-a", "-b", "-shop"]);
    let mut other = of(&[]);
    other[0].id = "/other".into();
    assert_eq!(counted.folders(&other), ["-shop"]);
    // None twice, nor one inside another.
    assert_eq!(
        counted.folders(&of(&["/shop/in", "/shop2"])),
        ["-a", "-b", "-shop"]
    );
    // Back, and gone for good.
    let year = KEEP_DAYS * SLOTS_A_DAY;
    counted.meet(&of(&["/a"]), now + 2 + year, &limits);
    assert_eq!(known(&counted), [is("/a", 0), is("/b", now + 2)]);
    counted.meet(&of(&["/a"]), now + 3 + year, &limits);
    assert_eq!((known(&counted), counted.missing), (vec![is("/a", 0)], 0));
    // Past the most, the first gone goes, and that is said; one there never does.
    counted.meet(&of(&["/b"]), now, &limits);
    counted.meet(&of(&["/c"]), now + 1, &limits);
    assert_eq!(known(&counted), [is("/b", now + 1), is("/c", 0)]);
    assert_eq!(counted.missing, now + 1);
    counted.meet(&of(&["/c", "/d", "/e"]), now + 2, &limits);
    assert_eq!(known(&counted), [is("/c", 0), is("/d", 0), is("/e", 0)]);
}

#[test]
fn a_log_that_went_before_it_was_read_is_said() {
    let mut lab = Lab::new();
    let shop = lab.text("shop");
    let line = |id: &str| said(id, NOW, &shop, "m", [1, 0, 0, 0]);
    let logs = ["a.jsonl", "b.jsonl"].map(|name| lab.log("shop", name));
    logs.iter()
        .for_each(|log| write(log, &line(&log.to_string_lossy())));
    aged(&logs[1], 60);
    lab.limits.pass = 1;
    let usage = lab.usage();
    assert!(lab.pass(&usage).left > 0);
    // Read to its end, it took nothing with it.
    fs::remove_file(&logs[0]).unwrap();
    // Not followed any more, a log is still there.
    usage.pass(&[lab.root()], &[], NOW);
    assert_eq!(lab.report(&usage).missing_ms, None);
    lab.pass(&usage);
    let kept = fs::read(lab.file()).unwrap();
    append(&logs[1], &line("more"));
    append(&logs[1], &line("still more"));
    assert!(lab.pass(&usage).left > 0);
    fs::remove_file(&logs[1]).unwrap();
    assert_eq!(lab.pass(&usage).left, 0);
    assert_eq!(lab.report(&lab.usage()).missing_ms, Some(NOW));
    // Never read at all, the same.
    fs::write(lab.file(), kept).unwrap();
    write(&logs[0], &line("new"));
    write(&logs[1], &line("old"));
    aged(&logs[1], 60);
    let usage = lab.usage();
    assert!(lab.pass(&usage).left > 0);
    fs::remove_file(&logs[1]).unwrap();
    lab.pass(&usage);
    assert_eq!(lab.report(&usage).missing_ms, Some(NOW));
    // Of days not asked, it is not said.
    let before = usage.report(&[lab.shop()], &[NOW + 1, NOW + 2], None);
    assert_eq!(before.missing_ms, None);
}

#[cfg(unix)]
#[test]
fn a_log_that_cannot_be_read_keeps_its_place_and_is_tried_again() {
    use std::os::unix::fs::PermissionsExt;
    if nix::unistd::geteuid().is_root() {
        // Root reads every log.
        return;
    }
    let may = |path: &Path, mode| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    let lab = Lab::new();
    let shop = lab.text("shop");
    let line = |id: &str, n| said(id, NOW, &shop, "m", [n, 0, 0, 0]);
    let (log, other) = (lab.log("shop", "a.jsonl"), lab.log("shop", "b.jsonl"));
    write(&log, &line("a", 1));
    let usage = lab.usage();
    lab.count(&usage);
    let at = |usage: &UsageHistory| {
        let kept = usage.counted();
        kept.as_ref().unwrap().logs[&log.display().to_string()]
    };
    let before = at(&usage);
    append(&log, &line("b", 10));
    write(&other, &line("c", 100));
    may(&log, 0);
    let error = format!(
        "Some session logs are not counted: cannot read {}: Permission denied (os error 13)",
        log.display()
    );
    for first in [true, false] {
        let pass = lab.pass(&usage);
        assert_eq!((pass.left, pass.error), (0, Some(error.clone())));
        let kept = Log {
            unread: true,
            ..before
        };
        assert_eq!(at(&usage), kept);
        assert_eq!(by_day(&lab.report(&usage))[1][0], 101);
        // Kept the first time only: nothing is new the second.
        assert_eq!(fs::remove_file(lab.file()).is_ok(), first);
    }
    assert!(!lab.finish(&usage, &log, never()));
    assert!(!at(&usage).unread);
    usage.leave(&shop, &[lab.root()], &[lab.shop()], NOW, never());
    assert!(at(&usage).unread);
    may(&log, 0o600);
    assert_eq!(lab.pass(&usage).error, None);
    let report = lab.report(&usage);
    assert_eq!((by_day(&report)[1][0], report.missing_ms), (111, None));
    // A folder whose logs cannot be listed, or looked at, has not lost them.
    let folder = log.parent().unwrap();
    let begin = format!(
        "Some session logs are not counted: cannot read {}",
        folder.display()
    );
    for mode in [0o000, 0o600] {
        may(folder, mode);
        let pass = lab.pass(&usage);
        may(folder, 0o700);
        assert!(pass.error.unwrap().starts_with(&begin));
        assert!(!at(&usage).unread);
    }
    assert_eq!(lab.pass(&usage), Pass::default());
}

#[test]
fn past_the_most_messages_the_oldest_become_sums_that_never_change() {
    let mut lab = Lab::new();
    lab.limits.messages = 8;
    let shop = lab.text("shop");
    // One an hour, the oldest first; three in the first hour, one of another model.
    let line = |n: u64| {
        let model = if n == 1 { "n" } else { "m" };
        said(
            &format!("m{n}"),
            NOW - (12 - n.max(2)) * HOUR,
            &shop,
            model,
            [1, 0, 0, 0],
        )
    };
    let log = lab.log("shop", "s.jsonl");
    let first: String = (0..8).map(line).collect();
    write(&log, &first);
    let usage = lab.usage();
    lab.count(&usage);
    let state = |usage: &UsageHistory| {
        let kept = usage.counted();
        let counted = kept.as_ref().unwrap();
        let sums = counted.sums.values().flatten().count();
        (counted.messages.len(), sums, counted.closed)
    };
    let hour = |n: u64| slot_of(NOW - (12 - n) * HOUR);
    assert_eq!(state(&usage), (8, 0, slot_of(NOW) - 400 * 96));
    append(&log, &(8..12).map(line).collect::<String>());
    lab.count(&usage);
    // The six newest stay open, and the hour before them known: seven messages, five in four sums.
    assert_eq!(state(&usage), (7, 4, hour(5) + 1));
    let report = lab.report(&usage);
    assert_eq!(by_day(&report)[1][0], 12);
    let models: Vec<u64> = report.projects[0]
        .models
        .iter()
        .map(|m| m.tokens.input)
        .collect();
    assert_eq!(models, [11, 1]);
    assert_eq!(report.missing_ms, None);
    // Read again from its start, with one of the closed time never seen: nothing changes there,
    // and that is said; one known there still grows.
    let grown = line(5).replace("\"input_tokens\":1", "\"input_tokens\":3");
    let never = said("late", NOW - 8 * HOUR, &shop, "m", [50, 0, 0, 0]);
    write(
        &log,
        &format!("{never}{grown}{}", (0..12).map(line).collect::<String>()),
    );
    lab.count(&usage);
    let report = lab.report(&usage);
    assert_eq!(by_day(&report)[1][0], 14);
    assert_eq!(report.missing_ms, Some(NOW - 8 * HOUR));
    // Many at one time: closed all the same.
    let many = |n: u64| said(&format!("x{n}"), NOW, &shop, "m", [100, 0, 0, 0]);
    append(&log, &(0..20).map(many).collect::<String>());
    lab.count(&usage);
    let (messages, _, closed) = state(&usage);
    assert_eq!((messages, closed), (0, slot_of(NOW) + 1));
    assert_eq!(by_day(&lab.report(&usage))[1][0], 2014);
    // The sums have a most too: the oldest go.
    lab.limits.sums = 1;
    let small = lab.usage();
    append(&log, "\n");
    lab.count(&small);
    assert_eq!(state(&small).1, 1);
    assert_eq!(by_day(&lab.report(&small))[1][0], 2000);
}

#[test]
fn everything_goes_after_thirteen_months() {
    let lab = Lab::new();
    let shop = lab.text("shop");
    let log = lab.log("shop", "s.jsonl");
    write(&log, &said("a", NOW, &shop, "m", [1, 0, 0, 0]));
    let usage = lab.usage();
    lab.count(&usage);
    let later = NOW + 400 * DAY;
    let count = |now: u64| {
        append(&log, "\n");
        usage.pass(&[lab.root()], &[lab.shop()], now);
        by_day(&lab.report(&usage))[1][0]
    };
    // An hour more is kept, for a record written across the closed time.
    assert_eq!(count(later), 1);
    assert_eq!(count(later + HOUR), 1);
    assert_eq!(count(later + HOUR + SLOT_MS), 0);
    // Said again, it is too old.
    write(&log, &said("a", NOW, &shop, "m", [1, 0, 0, 0]));
    assert_eq!(count(later + HOUR + SLOT_MS), 0);
}

#[test]
fn time_is_not_closed_while_older_logs_are_unread() {
    let mut lab = Lab::new();
    lab.limits.messages = 4;
    lab.limits.pass = 1;
    let shop = lab.text("shop");
    let line = |n: u64| said(&format!("m{n}"), NOW - n * HOUR, &shop, "m", [1, 0, 0, 0]);
    // The newest log first, each one message a pass.
    let (old, new) = (lab.log("shop", "a.jsonl"), lab.log("shop", "b.jsonl"));
    write(&new, &(0..6).map(line).collect::<String>());
    write(&old, &(6..12).map(line).collect::<String>());
    aged(&old, 60);
    let usage = lab.usage();
    lab.count(&usage);
    let report = lab.report(&usage);
    assert_eq!((by_day(&report)[1][0], report.missing_ms), (12, None));
    assert!(usage.counted().as_ref().unwrap().messages.len() <= 4);
    // Unless they are far too many: what is left out then is said.
    fs::remove_dir_all(lab.path("hive")).unwrap();
    lab.limits.unread = 6;
    let usage = lab.usage();
    lab.count(&usage);
    let report = lab.report(&usage);
    assert!(by_day(&report)[1][0] < 12);
    let missing = report.missing_ms.unwrap();
    assert!((NOW - 11 * HOUR..=NOW - 6 * HOUR).contains(&missing));
}

#[test]
fn what_is_known_begins_at_the_first_count_or_what_the_logs_still_said() {
    let lab = Lab::new();
    let shop = lab.text("shop");
    let work = lab.path("work/projects");
    let usage = lab.usage();
    assert_eq!(lab.report(&usage).since_ms, 0);
    lab.count(&usage);
    assert_eq!(lab.report(&usage).since_ms, NOW);
    let log = lab.log("shop", "s.jsonl");
    write(&log, &said("a", NOW - HOUR, &shop, "m", [1, 0, 0, 0]));
    let later = NOW + DAY;
    usage.pass(&[lab.root(), work.clone()], &[lab.shop()], later);
    let since = |root: Option<&Path>| usage.report(&[lab.shop()], &DAYS, root).since_ms;
    // Another account's is its own.
    assert_eq!(since(Some(&lab.root())), NOW - HOUR);
    assert_eq!(since(Some(&work)), later);
    assert_eq!(since(None), NOW - HOUR);
}

#[test]
fn past_the_most_places_messages_are_in_none_and_that_is_said() {
    let mut lab = Lab::new();
    lab.limits.places = 2;
    let (shop, fix) = (lab.text("shop"), lab.text("shop/.claude/worktrees/fix"));
    let line = |n: u64, cwd: &str| said(&format!("m{n}"), NOW, cwd, "m", [n, 0, 0, 0]);
    let log = lab.log("shop", "s.jsonl");
    // Folders in no worktree take no worktree's place.
    let lines = [
        line(1, "/away/1"),
        line(2, "/away/2"),
        line(4, &shop),
        line(8, &fix),
    ];
    write(&log, &lines.concat());
    let usage = lab.usage();
    lab.count(&usage);
    let report = lab.report(&usage);
    let rows = vec![("fix", false, [8, 0, 0, 0]), ("main", false, [4, 0, 0, 0])];
    assert_eq!(by_place(&report), [("shop", rows.clone())]);
    assert_eq!(report.missing_ms, None);
    let places = |usage: &UsageHistory| -> Vec<(bool, String)> {
        let kept = usage.counted();
        let places = kept.as_ref().unwrap().places.iter();
        places.map(|p| (p.at.is_some(), p.cwd.clone())).collect()
    };
    let none = String::new;
    let four = [
        (false, "/away/1".to_owned()),
        (false, "/away/2".to_owned()),
        (true, none()),
        (true, none()),
    ];
    assert_eq!(places(&usage), four);
    append(&log, &line(16, "/away/3"));
    append(&log, &line(32, &lab.text("shop/.claude/worktrees/old")));
    lab.count(&usage);
    let report = lab.report(&usage);
    assert_eq!(by_place(&report), [("shop", rows)]);
    assert_eq!(report.missing_ms, Some(NOW));
    assert_eq!(places(&usage), [&four[..], &[(false, none())]].concat());
    // One refused is remembered, and what is used in it later is missing too.
    let mut counted = Counted::default();
    let limits = Limits {
        places: 0,
        ..lab.limits
    };
    let projects = [lab.shop()];
    let mut reading = Reading::new(&mut counted, &projects, limits, NOW);
    let mut folder = |slot| {
        let place = reading.folder(&lab.root(), "/away/4", slot);
        let known: Vec<Option<u32>> = reading.folders.values().copied().collect();
        (place, known, reading.counted.missing)
    };
    assert_eq!(folder(5), (0, vec![None], 5));
    assert_eq!(folder(7), (0, vec![None], 7));
    // As many folders as are looked for in one pass.
    fs::remove_dir_all(lab.path("hive")).unwrap();
    lab.limits.folders = 3;
    let few = lab.usage();
    lab.count(&few);
    let report = lab.report(&few);
    assert_eq!(
        by_place(&report),
        [("shop", vec![("main", false, [4, 0, 0, 0])])]
    );
    assert_eq!(report.missing_ms, Some(NOW));
}

#[test]
fn a_file_written_by_hand_with_no_such_place_stops_nothing() {
    let lab = Lab::new();
    let mut counted = Counted::default();
    let message = Message(slot_of(NOW), 9, 0, [1; 4]);
    counted.messages.insert(1, message);
    counted.sums.insert(slot_of(NOW), vec![(9, 0, [1; 4])]);
    counted.forget_places();
    assert_eq!(counted.messages[&1].1, u32::MAX);
    assert_eq!(counted.sums[&slot_of(NOW)][0].0, u32::MAX);
    // Nor do sums no log could say, or a time past the last one.
    counted
        .sums
        .insert(u32::MAX, vec![(0, 0, [u64::MAX; 4]); 2]);
    lab.usage().file.write(&counted).unwrap();
    assert_eq!(lab.report(&lab.usage()).projects, []);
}

#[test]
fn a_folder_that_is_none_is_no_place() {
    let lab = Lab::new();
    let mut counted = Counted::default();
    let projects = [lab.shop()];
    let mut reading = Reading::new(&mut counted, &projects, lab.limits, NOW);
    let long = "d".repeat(CWD_LIMIT);
    for cwd in [&long, &format!("{long}d"), "/a\nb", "/ab"] {
        reading.folder(&lab.root(), cwd, 5);
    }
    let places: Vec<&str> = counted.places.iter().map(|p| p.cwd.as_str()).collect();
    assert_eq!(places, [&long, "", "/ab"]);
    // What is no folder is not one there was no room for.
    assert_eq!(counted.missing, 0);
}

#[test]
fn only_so_many_files_are_looked_at_in_all_and_more_are_said() {
    let mut lab = Lab::new();
    for name in [
        "a.jsonl",
        "b.jsonl",
        "s/subagents/c.jsonl",
        "s/subagents/d/e.jsonl",
    ] {
        write(&lab.log("shop", name), "\n");
    }
    // The project's folder, four in it, two in `subagents`, one in `d`.
    let mut found = |entries: usize| {
        lab.limits.entries = entries;
        let listing = lab.listed();
        (listing.logs.len(), listing.error)
    };
    assert_eq!(found(7), (4, None));
    let over = |n| {
        Some(format!(
            "Some session logs are not counted: there are over {n} files to look at"
        ))
    };
    let (logs, error) = found(6);
    assert_eq!((logs, error), (3, over(6)));
    assert_eq!(found(1), (0, over(1)));
    assert_eq!(found(0), (0, over(0)));
    // What was read of the others is kept, unless they are too many.
    lab.limits.entries = 7;
    let usage = lab.usage();
    lab.count(&usage);
    let logs = |usage: &UsageHistory| usage.counted().as_ref().unwrap().logs.len();
    assert_eq!(logs(&usage), 4);
    lab.limits.entries = 4;
    let four = lab.usage();
    assert!(lab.pass(&four).error.is_some());
    assert_eq!(logs(&four), 4);
    lab.limits.entries = 1;
    let few = lab.usage();
    lab.pass(&few);
    assert_eq!(logs(&few), 0);
}

#[cfg(unix)]
#[test]
fn past_the_most_files_the_project_folders_changed_last_are_looked_at() {
    let mut lab = Lab::new();
    let names = ["shop", "shop/a", "shop/b", "shop/c", "shop/d"];
    for (at, name) in names.iter().enumerate() {
        let log = lab.log(name, &format!("{at}.jsonl"));
        write(&log, "\n");
        // Neither the first nor the last by name.
        let folder = File::open(log.parent().unwrap()).unwrap();
        let ago = Duration::from_secs([40, 20, 10, 30, 50][at]);
        folder.set_modified(SystemTime::now() - ago).unwrap();
    }
    // The five folders, then a log in each of two.
    lab.limits.entries = 7;
    let mut found: Vec<PathBuf> = lab.listed().logs.into_iter().map(|log| log.path).collect();
    found.sort();
    let names = found.iter().map(|path| path.file_name().unwrap());
    assert_eq!(names.collect::<Vec<_>>(), ["1.jsonl", "2.jsonl"]);
}

#[test]
fn a_logs_folder_is_one_of_a_project_or_in_it() {
    let lab = Lab::new();
    write(&lab.log("shop", "a.jsonl"), "\n");
    write(&lab.log("shop/in/it", "b.jsonl"), "\n");
    write(&lab.log("sho", "c.jsonl"), "\n");
    write(&lab.log("zoo", "d.jsonl"), "\n");
    let mut found: Vec<String> = (lab.listed().logs.iter())
        .map(|log| log.path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    found.sort();
    assert_eq!(found, ["a.jsonl", "b.jsonl"]);
}

#[test]
fn what_is_within_the_limits_is_kept_as_it_is() {
    let limits = Limits {
        messages: 4,
        places: 1,
        ..Limits::default()
    };
    let now = slot_of(NOW);
    let mut counted = Counted::default();
    for (key, back) in [(0, 0), (1, 1), (2, 2), (3, 3), (4, 50)] {
        let message = Message(now - back, 0, 0, [1; 4]);
        counted.messages.insert(key, message);
    }
    let place = Place {
        root: String::new(),
        at: None,
        cwd: "/ab".into(),
    };
    counted.place(place.clone(), 1);
    let (again, other) = (
        counted.place(place.clone(), 1),
        Place {
            cwd: "/c".into(),
            ..place.clone()
        },
    );
    assert_eq!((again, counted.place(other, 1)), (Some(0), None));
    // Not while logs are unread.
    counted.bound(now, &limits, false);
    assert_eq!((counted.messages.len(), counted.closed), (5, oldest(now)));
    counted.bound(now, &limits, true);
    // One too many: the oldest is a sum; the ones in the last hour of the closed time stay.
    assert_eq!((counted.messages.len(), counted.closed), (4, now - 2));
    assert_eq!(counted.places, [place]);
}

#[test]
fn a_file_written_by_hand_never_overflows() {
    let mut sums = [1, u64::MAX, 0, 0];
    add(&mut sums, &[1; 4]);
    assert_eq!(sums, [2, u64::MAX, 1, 1]);
    assert_eq!(weight(&used(sums)), u64::MAX);
    let mut counted = Counted::default();
    let limits = Limits {
        messages: 1,
        ..Limits::default()
    };
    for key in 0..2 {
        counted
            .messages
            .insert(key, Message(u32::MAX, 0, 0, [1; 4]));
    }
    counted.bound(slot_of(NOW), &limits, true);
    assert_eq!(counted.closed, u32::MAX);
}

#[test]
fn models_past_the_most_told_apart_are_unknown_ones() {
    let mut counted = Counted::default();
    for n in 0..MODELS {
        assert_eq!(counted.model(Some(format!("m{n}"))), n as u32 + 1);
    }
    assert_eq!(counted.model(Some("one more".into())), 0);
    assert_eq!(counted.model(Some("m254".into())), 255);
    assert_eq!(counted.model(None), 0);
}

#[test]
fn a_report_lists_so_many_models_and_worktrees_and_sums_the_rest() {
    let names: Vec<String> = (1..=10).map(|n| format!("m{n}")).collect();
    let models: BTreeMap<u32, Sums> = (0..=10).map(|n| (n, [u64::from(n) + 1, 0, 0, 0])).collect();
    let shown = by_model(&models, &names);
    let shown: Vec<(Option<&str>, u64)> = (shown.iter())
        .map(|m| (m.model.as_deref(), m.tokens.input))
        .collect();
    let first = (3..=10)
        .rev()
        .map(|n| (Some(names[n - 1].as_str()), n as u64 + 1));
    // The unknown one's 1, and 2 and 3.
    let expected: Vec<_> = first.chain([(None, 6)]).collect();
    assert_eq!(shown, expected);

    // Eleven projects of 101 removed worktrees each: 100 of a project, 1000 in all.
    let path = |p: usize, w: usize| format!("/p{p}/w{w:03}");
    let projects: Vec<Project> = (0..11)
        .map(|p| project(&format!("/p{p}"), &format!("p{p}"), &[]))
        .collect();
    let ids: Vec<String> = projects.iter().map(|p| p.id.clone()).collect();
    let paths: Vec<Vec<String>> = (0..11)
        .map(|p| (0..101).map(|w| path(p, w)).collect())
        .collect();
    let used = |p: usize, w: usize| BTreeMap::from([(1, [1000 - (p * 10) as u64, w as u64, 0, 0])]);
    let of = |p: usize| (0..101).map(move |w| (w, used(p, w)));
    let tree = (0..11)
        .map(|p| {
            let worktrees = of(p).map(|(w, used)| (paths[p][w].as_str(), used));
            (ids[p].as_str(), worktrees.collect())
        })
        .collect();
    let rows = rows(&projects, &tree, &names);
    assert_eq!(rows.len(), 11);
    assert_eq!(rows[0].name, "p0");
    assert_eq!(rows[0].worktrees.len(), 100);
    // The least used one is not listed.
    assert_eq!(rows[0].worktrees[0].name, "w100");
    let others = |count, n| {
        Some(UsageOthers {
            count,
            tokens: tokens(&n),
        })
    };
    assert_eq!(rows[0].others, others(1, [1000, 0, 0, 0]));
    assert_eq!(rows[9].worktrees.len(), 100);
    assert_eq!(rows[10].worktrees, []);
    assert_eq!(rows[10].others, others(101, [101 * 900, 5050, 0, 0]));
    // No more than what is needed.
    let one = BTreeMap::from([("/p0", BTreeMap::from([("/p0/w", used(0, 1))]))]);
    assert_eq!(super::rows(&projects, &one, &names)[0].others, None);
}

#[test]
fn only_a_new_message_before_the_closed_time_is_left_out() {
    let lab = Lab::new();
    let shop = lab.text("shop");
    let projects = [lab.shop()];
    let mut counted = Counted {
        closed: slot_of(NOW),
        ..Counted::default()
    };
    let mut reading = Reading::new(&mut counted, &projects, lab.limits, NOW);
    let mut read = |id: &str, ms: u64| {
        reading.record(said(id, ms, &shop, "m", [1; 4]).as_bytes(), &lab.root());
        let mut slots: Vec<u32> = reading.counted.messages.values().map(|m| m.0).collect();
        slots.sort_unstable();
        (slots, reading.counted.missing)
    };
    let now = slot_of(NOW);
    assert_eq!(read("a", NOW + SLOT_MS), (vec![now + 1], 0));
    // Its first record's time, down to the closed one.
    assert_eq!(read("a", NOW - SLOT_MS), (vec![now + 1], 0));
    assert_eq!(read("a", NOW), (vec![now], 0));
    assert_eq!(read("b", NOW), (vec![now, now], 0));
    assert_eq!(read("c", NOW - SLOT_MS), (vec![now, now], now - 1));
}

#[test]
fn past_the_most_sums_the_oldest_go_and_that_is_said() {
    let now = slot_of(NOW);
    let limits = Limits {
        sums: 3,
        ..Limits::default()
    };
    let mut counted = Counted::default();
    for (back, sums) in [(3, 1), (2, 2), (1, 1), (0, 2)] {
        let sums = (0..sums).map(|model| (0, model, [1; 4])).collect();
        counted.sums.insert(now - back, sums);
    }
    counted.bound(now, &limits, true);
    let kept: Vec<u32> = counted.sums.keys().copied().collect();
    assert_eq!((kept, counted.missing), (vec![now - 1, now], now - 2));
    counted.missing = 0;
    counted.bound(now, &limits, true);
    assert_eq!((counted.sums.len(), counted.missing), (2, 0));
}

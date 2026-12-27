use std::fs;
use std::io::Write as _;
use std::time::{Duration, SystemTime};

use hive_protocol::Worktree;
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

    fn pass(&self, usage: &UsageHistory) -> Pass {
        usage.pass(&[self.root()], &[self.shop()], NOW)
    }

    /// Passes until everything is counted; how many it took.
    fn count(&self, usage: &UsageHistory) -> usize {
        let passes = (1..1000).find(|_| self.pass(usage).left == 0);
        passes.unwrap()
    }

    /// The report of the shop over the two days up to tomorrow's midnight.
    fn report(&self, usage: &UsageHistory) -> (Vec<UsageDay>, Vec<UsageProject>) {
        usage.report(&[self.shop()], &DAYS, None)
    }
}

/// The midnights (UTC) around yesterday and today.
const DAYS: [u64; 3] = [NOW - 36 * HOUR, NOW - 12 * HOUR, NOW + 12 * HOUR];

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
fn by_day(report: &(Vec<UsageDay>, Vec<UsageProject>)) -> Vec<[u64; 4]> {
    report.0.iter().map(|day| parts(&day.tokens)).collect()
}

/// A project's name, and each worktree's name, whether it is removed, and tokens.
type Row<'a> = (&'a str, Vec<(&'a str, bool, [u64; 4])>);

fn by_place(report: &(Vec<UsageDay>, Vec<UsageProject>)) -> Vec<Row<'_>> {
    let projects = report.1.iter();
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
    assert_eq!(report.0[0].from_ms, DAYS[0]);
    let rows = [
        ("fix", false, [11, 22, 33, 1044]),
        ("main", false, [8, 55, 100, 10]),
    ];
    assert_eq!(by_place(&report), [("shop", rows.to_vec())]);
    let shop = &report.1[0];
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
    assert_eq!(none, (vec![], vec![]));
    let left = usage.report(&[], &DAYS, None);
    assert_eq!((by_day(&left), left.1), (vec![[0; 4]; 2], vec![]));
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
        assert_ne!(clean.1, []);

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
    // Only the newest logs are followed.
    lab.limits.logs = 1;
    fs::remove_file(lab.file()).unwrap();
    let newest = lab.usage();
    lab.count(&newest);
    assert_eq!(by_day(&lab.report(&newest))[1][0], 100);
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
        let (mut logs, _) = listed(&[lab.root()], &[lab.shop()], &lab.limits);
        logs.retain(|l| l.path.ends_with("s.jsonl"));
        fs::remove_file(&log).unwrap();
        std::os::unix::fs::symlink(&secret, &log).unwrap();
        let mut counted = Counted::default();
        let projects = [lab.shop()];
        let mut reading = Reading::new(&mut counted, &projects, lab.limits, NOW);
        assert_eq!(reading.log(&logs[0], 1000), 0);
        assert!(counted.messages.is_empty());
        // Nor tried again until it changes.
        assert_eq!(logs[0].left(counted.logs.get(&logs[0].key())), 0);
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
    assert_eq!(by_day(&lab.report(&usage))[1][0], 1);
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
    assert_eq!(report.1[0].worktrees[2].path, far);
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
        error.starts_with(&format!("Cannot read {}: ", file.display())),
        "{error}"
    );
    let of = |root: Option<&Path>| {
        let report = usage.report(&[lab.shop()], &DAYS, root);
        assert_eq!(by_day(&report)[1], parts(&report.1[0].tokens));
        by_day(&report)[1][0]
    };
    assert_eq!(
        (of(Some(&lab.root())), of(Some(&work)), of(None)),
        (1, 10, 11)
    );
    let nobody = usage.report(&[lab.shop()], &DAYS, Some(Path::new("/nobody")));
    assert_eq!(nobody.1, []);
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
    let (roots, projects) = ([lab.root()], [lab.shop()]);
    // Outside every projects folder: nothing.
    usage.finish(&lab.path("shop/s.jsonl"), &roots, &projects, NOW);
    assert!(!lab.file().exists());
    usage.finish(&log, &roots, &projects, NOW);
    assert_eq!(by_day(&lab.report(&lab.usage()))[1][0], 111);
    // Nothing more to count: nothing is written.
    let before = fs::metadata(lab.file()).unwrap().modified().unwrap();
    usage.finish(&log, &roots, &projects, NOW);
    assert_eq!(
        fs::metadata(lab.file()).unwrap().modified().unwrap(),
        before
    );
    // One that cannot be kept is only a warning.
    fs::remove_dir_all(lab.path("hive")).unwrap();
    write(&lab.path("hive"), "");
    append(&log, &line("e", 5));
    usage.finish(&log, &roots, &projects, NOW);
    assert_eq!(by_day(&lab.report(&usage))[1][0], 116);
    let pass = lab.pass(&usage);
    let error = pass.error.unwrap();
    assert!(
        error.starts_with("Cannot keep the usage counted: "),
        "{error}"
    );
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
    let models: Vec<u64> = report.1[0].models.iter().map(|m| m.tokens.input).collect();
    assert_eq!(models, [11, 1]);
    // Read again from its start, with one of the closed time never seen: nothing changes there;
    // one known there still grows.
    let grown = line(5).replace("\"input_tokens\":1", "\"input_tokens\":3");
    let never = said("late", NOW - 8 * HOUR, &shop, "m", [50, 0, 0, 0]);
    write(
        &log,
        &format!("{never}{grown}{}", (0..12).map(line).collect::<String>()),
    );
    lab.count(&usage);
    assert_eq!(by_day(&lab.report(&usage))[1][0], 14);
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
fn past_the_most_places_the_ones_in_no_worktree_go() {
    let mut lab = Lab::new();
    lab.limits.places = 2;
    let (shop, fix) = (lab.text("shop"), lab.text("shop/.claude/worktrees/fix"));
    let line = |n: u64, cwd: &str| said(&format!("m{n}"), NOW, cwd, "m", [n, 0, 0, 0]);
    let lines = [
        line(1, "/away/1"),
        line(2, "/away/2"),
        line(4, &shop),
        line(8, &fix),
    ];
    write(&lab.log("shop", "s.jsonl"), &lines.concat());
    let usage = lab.usage();
    lab.count(&usage);
    let report = lab.report(&usage);
    let rows = vec![("fix", false, [8, 0, 0, 0]), ("main", false, [4, 0, 0, 0])];
    assert_eq!(by_place(&report), [("shop", rows)]);
    let places: Vec<(bool, String)> = {
        let kept = usage.counted();
        let places = kept.as_ref().unwrap().places.iter();
        places.map(|p| (p.at.is_some(), p.cwd.clone())).collect()
    };
    let none = String::new;
    assert_eq!(places, [(true, none()), (true, none()), (false, none())]);
    // A file written by hand with a place that is not there: no place still.
    let mut counted = Counted::default();
    let message = Message(slot_of(NOW), 9, 0, [1; 4]);
    counted.messages.insert(1, message);
    counted.sums.insert(slot_of(NOW), vec![(9, 0, [1; 4])]);
    counted.forget_places(0);
    assert_eq!(counted.messages[&1].1, u32::MAX);
    assert_eq!(counted.sums[&slot_of(NOW)][0].0, u32::MAX);
    // Nor do sums no log could say, or a time past the last one, stop the service.
    counted
        .sums
        .insert(u32::MAX, vec![(0, 0, [u64::MAX; 4]); 2]);
    lab.usage().file.write(&counted).unwrap();
    assert_eq!(lab.report(&lab.usage()).1, []);
}

#[test]
fn a_folder_that_is_none_is_no_place() {
    let lab = Lab::new();
    let mut counted = Counted::default();
    let projects = [lab.shop()];
    let mut reading = Reading::new(&mut counted, &projects, lab.limits, NOW);
    let long = "d".repeat(CWD_LIMIT);
    for cwd in [&long, &format!("{long}d"), "/a\nb", "/ab"] {
        reading.folder(&lab.root(), cwd);
    }
    let places: Vec<&str> = counted.places.iter().map(|p| p.cwd.as_str()).collect();
    assert_eq!(places, [&long, "", "/ab"]);
}

#[test]
fn only_so_many_entries_of_a_folder_are_looked_at() {
    let mut lab = Lab::new();
    for name in ["a.jsonl", "b.jsonl", "c.jsonl"] {
        write(&lab.log("shop", name), "\n");
    }
    let mut found = |entries: usize| {
        lab.limits.entries = entries;
        listed(&[lab.root()], &[lab.shop()], &lab.limits).0.len()
    };
    assert_eq!([found(2), found(3), found(4)], [2, 3, 3]);
    // Of a session's folders together.
    for name in ["s/subagents/a.jsonl", "s/subagents/b.jsonl"] {
        write(&lab.log("one", name), "\n");
    }
    let mut logs = Vec::new();
    in_folder(&lab.root(), &lab.log("one", ""), None, 2, &mut logs);
    assert_eq!(logs.len(), 1);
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
    counted.place(place.clone());
    counted.bound(now, &limits);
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
    counted.bound(slot_of(NOW), &limits);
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

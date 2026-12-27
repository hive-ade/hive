//! What Hive's terminals take of the machine (37.7): each terminal's processes and their sums, and
//! the processes that closed terminals left behind. `daemon::resources` reads the process table
//! ([`crate::procs::Table`]) while an app shows them, and never otherwise.
//!
//! **Whose a process is.** A terminal's shell starts with [`TERMINAL_KEY`] set to a value no other
//! terminal of any run of any Hive gets ([`Keys`]), and what is started in it inherits it, `setsid`
//! or not. A live terminal's processes are those of its session, those with its key (but an app's
//! that the system opened, and what is under it), and what any of them started. A process is left
//! behind only when that is proven, and in doubt it is not listed:
//!
//! - it belongs to no live terminal;
//! - it has the key of a closed terminal of this Hive (this run's, not open now; or another run's,
//!   whose service no longer runs), or no key to read and a parent left behind;
//! - neither it nor any process above it, up to the system's first, is one that explains why it
//!   runs or one Hive knows nothing of: this service, another Hive, an app the system opened, a
//!   terminal multiplexer ([`MULTIPLEXERS`]), an `ssh`, another user's process, or one that is not
//!   in the table;
//! - nor is any of them at work in a terminal: one with a controlling terminal
//!   ([`Sample::terminal`]) explains itself, what is above it (the server of any multiplexer, an
//!   editor with a terminal open) and all that is under those; but not the system's own
//!   ([`ADOPTERS`]), which only took it in.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::path::Path;
use std::time::{Duration, Instant};

use hive_protocol::ProcessUse;
#[cfg(doc)]
use hive_protocol::TERMINAL_KEY;

use crate::procs::Sample;

/// The most processes sent of one terminal, the busiest; its sums count them all.
pub const PROCESSES: usize = 100;
/// The most processes left behind sent.
pub const LEFT: usize = 200;
/// How much more CPU a row must use to pass another (a twentieth of a core, in thousandths of
/// one), so rows do not trade places at every sample.
const CLEAR: u32 = 50;

/// Hive's own programs, never listed as left behind: its service runs terminals of its own (a
/// Hive developed in a Hive terminal).
const HIVE: [&str; 4] = ["hive", "hive-app", "hive-plugins", "Hive"];
/// A connection's master (`ControlPersist`) may carry other terminals' sessions, and Hive's own
/// link: never listed as left behind.
const SSH: &str = "ssh";
/// The system's own, which take in every process whose parent is gone: a terminal somewhere under
/// one (all of the desktop's are under `systemd --user`) says nothing of the others there.
const ADOPTERS: [&str; 2] = ["systemd", "launchd"];
/// The programs made to outlive a terminal, never left behind, nor anything under them. Any other
/// is known by the terminals it holds; these also when Hive sees none: a pane whose program is
/// over, or is another user's, which macOS hides.
const MULTIPLEXERS: [&str; 3] = ["tmux", "screen", "zellij"];

/// Whether `name` is a multiplexer's: "tmux", "tmux:" (its title), "SCREEN", "screen-4.9.1".
fn multiplexes(name: &str) -> bool {
    let program = name.split([' ', ':', '-']).next().unwrap_or_default();
    MULTIPLEXERS.iter().any(|m| program.eq_ignore_ascii_case(m))
}

/// One process: its pid and when it started.
pub type Id = (i32, u64);

fn id(process: &Sample) -> Id {
    (process.pid, process.started)
}

/// Makes and reads the terminals' keys: `<service's pid>.<its start>:<terminal>:<place>`.
#[derive(Debug, Clone)]
pub struct Keys {
    /// This service, which makes no key when the system does not tell when it started.
    me: Option<Id>,
    /// Where its pids count, and the install's bin folder: another Hive's terminals are not this
    /// one's, nor are those of a container with the same home.
    place: String,
}

/// What a key says.
#[derive(Debug, PartialEq, Eq)]
enum Origin {
    /// A terminal of this run.
    Mine(u32),
    /// A terminal of another run, by its service.
    Earlier(Id),
}

impl Keys {
    /// The keys of the service `me`, in the pid namespace `namespace` (empty: the system has
    /// none), for the install of `bin`.
    pub fn of_service(me: Option<Id>, namespace: &str, bin: &Path) -> Self {
        let place = format!("{namespace}{}", bin.to_string_lossy());
        Self { me, place }
    }

    /// The key of this run's `terminal`.
    pub fn of(&self, terminal: u32) -> Option<String> {
        let (pid, started) = self.me?;
        Some(format!("{pid}.{started}:{terminal}:{}", self.place))
    }

    /// What `key` says; `None` when it is no key of this place's.
    fn origin(&self, key: &str) -> Option<Origin> {
        let mut parts = key.splitn(3, ':');
        let (pid, started) = parts.next()?.split_once('.')?;
        let service = (pid.parse().ok()?, started.parse().ok()?);
        let terminal = parts.next()?.parse().ok()?;
        if parts.next()? != self.place {
            return None;
        }
        Some(match self.me == Some(service) {
            true => Origin::Mine(terminal),
            false => Origin::Earlier(service),
        })
    }
}

/// Whose the processes of a table are.
#[derive(Debug, Default)]
pub struct Found<'a> {
    /// The live terminals' processes.
    pub terminals: HashMap<u32, Vec<&'a Sample>>,
    /// Those left behind.
    pub left: Vec<&'a Sample>,
    /// The processes each one started.
    children: HashMap<i32, Vec<&'a Sample>>,
}

impl<'a> Found<'a> {
    /// The processes of `table` that are of the terminals `live` (each with its session), closed
    /// ones held for their Undo among them, and those left behind, as the module says.
    pub fn among(table: &'a [Sample], live: &HashMap<u32, i32>, keys: &Keys) -> Self {
        let me = keys.me.map_or(0, |(pid, _)| pid);
        // Never 0 or 1: they are the system's, whatever the table says of them.
        let table = || table.iter().filter(|p| p.pid > 1 && p.pid != me);
        let mut children: HashMap<i32, Vec<&Sample>> = HashMap::new();
        for process in table() {
            children.entry(process.ppid).or_default().push(process);
        }
        let by_pid: HashMap<i32, &Sample> = table().map(|p| (p.pid, p)).collect();
        // A process and those above it, as far as the table goes; no longer than it, whatever
        // the parents say.
        let line = |p: &'a Sample| {
            let above = |p: &&'a Sample| by_pid.get(&p.ppid).copied();
            std::iter::successors(Some(p), above).take(by_pid.len())
        };
        let origin = |p: &Sample| p.key.as_deref().and_then(|key| keys.origin(key));

        let sessions: HashMap<i32, u32> =
            live.iter().map(|(id, session)| (*session, *id)).collect();
        let seed = |p: &&'a Sample| {
            let keyed = || match origin(p) {
                // Not an app opened from it (`open`), which is the system's, nor what that runs.
                Some(Origin::Mine(terminal)) if live.contains_key(&terminal) => {
                    (line(p).all(|p| p.session != 1)).then_some(terminal)
                }
                _ => None,
            };
            sessions.get(&p.session).copied().or_else(keyed)
        };
        let mut of: HashMap<i32, u32> = HashMap::new();
        let mut terminals: HashMap<u32, Vec<&Sample>> = HashMap::new();
        let mut next: Vec<(&Sample, u32)> = Vec::new();
        for (process, terminal) in table().filter_map(|p| Some((p, seed(&p)?))) {
            of.insert(process.pid, terminal);
            next.push((process, terminal));
        }
        // Each process is taken once, so this ends whatever the parents say.
        while let Some((process, terminal)) = next.pop() {
            terminals.entry(terminal).or_default().push(process);
            for child in children.get(&process.pid).into_iter().flatten() {
                of.entry(child.pid).or_insert_with(|| {
                    next.push((child, terminal));
                    terminal
                });
            }
        }

        let running: HashSet<Id> = table().map(id).collect();
        let closed = |p: &Sample| match origin(p) {
            Some(Origin::Mine(terminal)) => !live.contains_key(&terminal),
            Some(Origin::Earlier(service)) => !running.contains(&service),
            None => false,
        };
        // Those at work in a terminal, and all above them.
        let in_terminal = table().filter(|p| p.terminal).flat_map(line);
        let at_work = in_terminal.filter(|p| !ADOPTERS.contains(&p.name.as_str()));
        let at_work: HashSet<i32> = at_work.map(|p| p.pid).collect();
        // One that explains why it and what is under it run. The session 1 is launchd's: an app
        // opened from a terminal gets the terminal's environment.
        let explained = |p: &Sample| {
            let kept = HIVE.contains(&p.name.as_str()) || p.name == SSH || multiplexes(&p.name);
            !p.mine || p.session == 1 || kept || at_work.contains(&p.pid)
        };
        // Every process above it is known, up to the system's first, and none explains it.
        let orphan = |p: &'a Sample| {
            let known = line(p).last().is_some_and(|top| top.ppid <= 1);
            known && !line(p).any(explained)
        };
        let left = table().filter(|p| closed(p) && !of.contains_key(&p.pid) && orphan(p));
        let mut left: Vec<&Sample> = left.collect();
        let mut taken: HashSet<i32> = left.iter().map(|p| p.pid).collect();
        let mut next = left.clone();
        while let Some(process) = next.pop() {
            let started = children.get(&process.pid).into_iter().flatten();
            // With a key of its own, only what that key says counts.
            let started =
                started.filter(|p| p.key.is_none() && !of.contains_key(&p.pid) && !explained(p));
            let new: Vec<&Sample> = started.filter(|p| taken.insert(p.pid)).copied().collect();
            next.extend(&new);
            left.extend(new);
        }
        Self {
            terminals,
            left,
            children,
        }
    }

    /// What the process `pid` started, and what those did, whatever they are: they may stop once
    /// it ends. Agents first: they are what the user must not miss.
    pub fn below(&self, pid: i32) -> Vec<&'a Sample> {
        let (mut below, mut seen, mut next) = (Vec::new(), HashSet::from([pid]), vec![pid]);
        while let Some(pid) = next.pop() {
            for child in self.children.get(&pid).into_iter().flatten() {
                if seen.insert(child.pid) {
                    next.push(child.pid);
                    below.push(*child);
                }
            }
        }
        below.sort_by_key(|p| p.name != "claude");
        below
    }
}

/// What a terminal's processes, or those left behind, use together.
#[derive(Debug, PartialEq, Eq)]
pub struct Sum {
    pub cpu: Option<u32>,
    pub memory: u64,
    /// The busiest first, at most the cap.
    pub processes: Vec<ProcessUse>,
    /// How many more there are.
    pub more: u32,
}

/// Turns a table and the one before it into what is shown: the CPU used between them, in an
/// order steady enough to read. It keeps the last table's times and the last order only.
#[derive(Debug, Default)]
pub struct Meter {
    last: Option<(Instant, HashMap<Id, Duration>)>,
    terminals: Vec<u32>,
    processes: HashMap<u32, Vec<Id>>,
    left: Vec<Id>,
}

impl Meter {
    /// The terminals' use and that of the processes left behind, `table` read at `now`.
    pub fn measure(
        &mut self,
        table: &[Sample],
        found: &Found,
        now: Instant,
    ) -> (Vec<(u32, Sum)>, Sum) {
        let last = self.last.take();
        let rate = |p: &Sample| {
            let (at, times) = last.as_ref()?;
            let used = p.cpu.saturating_sub(*times.get(&id(p))?).as_nanos();
            // Two tables read at once say nothing.
            let thousandths = (used * 1000).checked_div(now.duration_since(*at).as_nanos())?;
            Some(u32::try_from(thousandths).unwrap_or(u32::MAX))
        };
        let mut processes = HashMap::new();
        let mut terminals: Vec<(u32, Sum)> = Vec::new();
        for (terminal, of) in &found.terminals {
            let before = self.processes.get(terminal).map_or(&[][..], Vec::as_slice);
            let (sum, order) = sum(of, before, PROCESSES, rate);
            processes.insert(*terminal, order);
            terminals.push((*terminal, sum));
        }
        let use_of = |(_, sum): &(u32, Sum)| (sum.cpu, sum.memory);
        arrange(&mut terminals, &self.terminals, |(id, _)| *id, use_of);
        let (left, order) = sum(&found.left, &self.left, LEFT, rate);
        self.terminals = terminals.iter().map(|(id, _)| *id).collect();
        self.processes = processes;
        self.left = order;
        self.last = Some((now, table.iter().map(|p| (id(p), p.cpu)).collect()));
        (terminals, left)
    }
}

/// What `of` use together, in the order that follows `before`, and that order.
fn sum(
    of: &[&Sample],
    before: &[Id],
    cap: usize,
    rate: impl Fn(&Sample) -> Option<u32>,
) -> (Sum, Vec<Id>) {
    let mut all: Vec<(Id, ProcessUse)> = (of.iter())
        .map(|p| {
            let shown = ProcessUse {
                // Never negative: `Found` takes none below 2.
                pid: p.pid.unsigned_abs(),
                started: p.started,
                name: p.name.clone(),
                cpu: rate(p),
                memory: p.memory,
            };
            (id(p), shown)
        })
        .collect();
    arrange(&mut all, before, |(id, _)| *id, |(_, p)| (p.cpu, p.memory));
    let known = all.iter().filter_map(|(_, p)| p.cpu);
    let sum = Sum {
        // Unknown until one of them is.
        cpu: known.reduce(u32::saturating_add),
        memory: (all.iter()).fold(0, |sum, (_, p)| sum.saturating_add(p.memory)),
        more: u32::try_from(all.len().saturating_sub(cap)).unwrap_or(u32::MAX),
        processes: all.iter().take(cap).map(|(_, p)| p.clone()).collect(),
    };
    (sum, all.into_iter().map(|(id, _)| id).collect())
}

/// Puts `items` in the order `before` had them, new ones last, the most memory first; then each
/// that clearly uses more CPU ([`CLEAR`]) than one above it goes above that one.
fn arrange<T, K: Eq + Hash>(
    items: &mut [T],
    before: &[K],
    key: impl Fn(&T) -> K,
    used: impl Fn(&T) -> (Option<u32>, u64),
) {
    let places: HashMap<&K, usize> = before.iter().enumerate().map(|(at, k)| (k, at)).collect();
    items.sort_by_key(|item| {
        let place = places.get(&key(item)).copied();
        (place.unwrap_or(usize::MAX), Reverse(used(item).1))
    });
    let cpu = |item: &T| used(item).0.unwrap_or(0);
    for at in 1..items.len() {
        let least = cpu(&items[at]);
        let below = |other: &T| cpu(other).saturating_add(CLEAR) < least;
        if let Some(to) = items[..at].iter().position(below) {
            items[to..=at].rotate_right(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: Id = (500, 9);

    fn keys() -> Keys {
        Keys::of_service(Some(ME), "", Path::new("/h/bin"))
    }

    /// The process `pid` of `ppid`, leading its own session.
    fn process(pid: i32, ppid: i32) -> Sample {
        Sample {
            pid,
            ppid,
            session: pid,
            terminal: false,
            started: pid.unsigned_abs().into(),
            cpu: Duration::ZERO,
            memory: 1,
            name: "node".into(),
            mine: true,
            key: None,
        }
    }

    fn keyed(pid: i32, ppid: i32, key: &str) -> Sample {
        Sample {
            key: Some(key.into()),
            ..process(pid, ppid)
        }
    }

    fn pids(of: &[&Sample]) -> Vec<i32> {
        let mut pids: Vec<i32> = of.iter().map(|p| p.pid).collect();
        pids.sort();
        pids
    }

    /// The terminals' and the left behind's pids of `table`, the terminals 1 and 2 of the sessions
    /// 10 and 20 live.
    fn found(table: &[Sample]) -> (Vec<i32>, Vec<i32>, Vec<i32>) {
        let live = HashMap::from([(1, 10), (2, 20)]);
        let found = Found::among(table, &live, &keys());
        let of = |id| found.terminals.get(&id).map_or(vec![], |of| pids(of));
        (of(1), of(2), pids(&found.left))
    }

    #[test]
    fn a_key_names_its_terminal_its_run_and_its_install() {
        let keys = keys();
        assert_eq!(keys.of(4).as_deref(), Some("500.9:4:/h/bin"));
        assert_eq!(keys.origin("500.9:4:/h/bin"), Some(Origin::Mine(4)));
        assert_eq!(
            keys.origin("500.8:4:/h/bin"),
            Some(Origin::Earlier((500, 8)))
        );
        // A folder may hold a colon.
        let odd = Keys::of_service(Some(ME), "", Path::new("/a:b"));
        assert_eq!(odd.origin(&odd.of(4).unwrap()), Some(Origin::Mine(4)));
        // Nor does a container's service, with this home and its own pids, make this one's.
        let boxed = Keys::of_service(Some((7, 7)), "pid:[40]", Path::new("/h/bin"));
        let key = boxed.of(4).unwrap();
        assert_eq!(key, "7.7:4:pid:[40]/h/bin");
        assert_eq!(boxed.origin(&key), Some(Origin::Mine(4)));
        assert_eq!(keys.origin(&key), None);
        assert_eq!(boxed.origin("500.9:4:/h/bin"), None);
        for not in [
            "",
            "4",
            "500.9:4",
            "500.9:4:/other/bin",
            "500.9:x:/h/bin",
            "x.9:4:/h/bin",
            "500.x:4:/h/bin",
            "5009:4:/h/bin",
        ] {
            assert_eq!(keys.origin(not), None, "{not}");
        }
        // A service that cannot tell itself from another run makes none, and proves nothing.
        let none = Keys::of_service(None, "", Path::new("/h/bin"));
        assert_eq!(none.of(4), None);
    }

    #[test]
    fn a_live_terminals_processes_are_its_sessions_its_keys_and_what_they_started() {
        let in_session = |pid, session| Sample {
            session,
            ..process(pid, 1)
        };
        let table = [
            in_session(10, 10),
            in_session(11, 10),
            // Detached, still its child; that one's child, in a third session.
            process(12, 11),
            process(13, 12),
            // Detached and its parent gone: its key tells.
            keyed(14, 1, "500.9:1:/h/bin"),
            process(15, 14),
            in_session(20, 20),
            // Its session wins over its key, and its key over its parent.
            Sample {
                key: Some("500.9:1:/h/bin".into()),
                ..in_session(21, 20)
            },
            keyed(22, 11, "500.9:2:/h/bin"),
            // Another Hive's service run in a terminal, and its terminals.
            Sample {
                name: "hive".into(),
                ..process(16, 11)
            },
            keyed(17, 16, "16.16:1:/dev/bin"),
            // Another user's in the session (`sudo`).
            Sample {
                mine: false,
                ..in_session(18, 10)
            },
            process(30, 1),
            // An app it opened with `open`, and what that runs.
            Sample {
                key: Some("500.9:1:/h/bin".into()),
                ..in_session(31, 1)
            },
            keyed(32, 31, "500.9:1:/h/bin"),
            keyed(33, 32, "500.9:1:/h/bin"),
            // A multiplexer it started, and what that runs, count: they are its use.
            Sample {
                name: "tmux".into(),
                ..keyed(34, 1, "500.9:1:/h/bin")
            },
            keyed(35, 34, "500.9:1:/h/bin"),
        ];
        let expected = (
            vec![10, 11, 12, 13, 14, 15, 16, 17, 18, 34, 35],
            vec![20, 21, 22],
            vec![],
        );
        assert_eq!(found(&table), expected);
    }

    #[test]
    fn a_process_is_left_behind_only_when_it_is_proven() {
        let closed = "500.9:3:/h/bin";
        let named = |name: &str, process| Sample {
            name: name.into(),
            ..process
        };
        let table = [
            // Of a closed terminal, and what it started, its environment hidden.
            keyed(40, 1, closed),
            process(41, 40),
            process(42, 41),
            // Of an earlier run, whose service is gone; and of one whose service still runs.
            keyed(43, 1, "7.6:1:/h/bin"),
            keyed(44, 1, "600.600:1:/h/bin"),
            process(600, 1),
            // A pid used again since is not that service.
            keyed(45, 1, "600.1:1:/h/bin"),
            // No proof: no key, another install's, another user's.
            process(46, 1),
            keyed(47, 40, "500.9:3:/dev/bin"),
            Sample {
                mine: false,
                ..keyed(49, 1, closed)
            },
            // The system's own session: an app opened from the terminal; its child.
            Sample {
                session: 1,
                ..keyed(50, 1, closed)
            },
            process(51, 50),
            // Hive itself, and what a service of another install runs.
            named("hive", keyed(52, 1, closed)),
            named("hive-app", keyed(53, 1, closed)),
            named("hive-plugins", keyed(54, 1, closed)),
            named("Hive", keyed(55, 1, closed)),
            process(56, 52),
            keyed(500, 1, closed),
            // Under one left behind, but Hive, or a multiplexer and what it runs.
            named("hive", process(59, 40)),
            named("tmux", process(60, 40)),
            process(61, 60),
            // A connection others may share, and what it runs; an agent of keys is no connection.
            named("ssh", keyed(62, 1, closed)),
            keyed(63, 62, closed),
            named("ssh-agent", keyed(64, 1, closed)),
            // Of a live terminal, though a left one started it.
            Sample {
                session: 10,
                ..process(57, 40)
            },
            keyed(58, 40, "500.9:2:/h/bin"),
            // Never the system's first two.
            keyed(0, 0, closed),
            Sample {
                session: 5,
                ..keyed(1, 0, closed)
            },
            keyed(-5, 1, closed),
        ];
        let (one, two, left) = found(&table);
        assert_eq!((one, two), (vec![57], vec![58]));
        assert_eq!(left, [40, 41, 42, 43, 45, 64]);
    }

    /// What runs under a live process that explains it is at work, whatever closed terminal its
    /// key names: an editor's own terminals, another Hive's language servers, a `tmux` pane.
    #[test]
    fn nothing_under_a_live_app_a_hive_or_a_multiplexer_is_left_behind() {
        const NONE: [i32; 0] = [];
        let closed = "500.9:3:/h/bin";
        let above = |change: fn(&mut Sample)| {
            let mut above = keyed(70, 1, closed);
            change(&mut above);
            // Its child and grandchild, each in a session of its own.
            let table = [above, keyed(71, 70, closed), keyed(72, 71, closed)];
            found(&table).2
        };
        assert_eq!(above(|_| {}), [70, 71, 72]);
        assert_eq!(above(|p| p.key = None), [71, 72]);
        assert_eq!(above(|p| p.session = 1), NONE);
        assert_eq!(above(|p| p.mine = false), NONE);
        assert_eq!(above(|p| p.name = "hive".into()), NONE);
        assert_eq!(above(|p| p.name = "tmux:".into()), NONE);
        assert_eq!(above(|p| p.name = "SCREEN".into()), NONE);
        assert_eq!(above(|p| p.name = "screen-4.9.1".into()), NONE);
        assert_eq!(above(|p| p.name = "zellij".into()), NONE);
        assert_eq!(above(|p| p.name = "node tmux".into()), [70, 71, 72]);
        // This service's own; and one whose parent the table does not hold (another user's is
        // hidden on macOS): nothing is known of it.
        assert_eq!(above(|p| p.ppid = ME.0), NONE);
        assert_eq!(above(|p| (p.pid, p.started) = ME), NONE);
        assert_eq!(above(|p| p.pid = 69), [69]);
        // Its parent is of no system's: the first's.
        assert_eq!(above(|p| p.ppid = 0), [70, 71, 72]);
    }

    /// Whatever holds terminals (a multiplexer of any name, an editor with one open) is at work
    /// as long as one of them is, and so is all it runs.
    #[test]
    fn nothing_with_a_terminal_above_or_under_it_is_left_behind() {
        let closed = "500.9:3:/h/bin";
        let left = |in_terminal: &[i32]| {
            // A server, its pane's shell, an agent there and the agent's detached server; another
            // child of the server; and one that has nothing to do with it.
            let table = [
                keyed(70, 1, closed),
                keyed(71, 70, closed),
                keyed(72, 71, closed),
                keyed(73, 72, closed),
                process(74, 70),
                keyed(80, 1, closed),
            ]
            .map(|p| Sample {
                terminal: in_terminal.contains(&p.pid),
                ..p
            });
            found(&table).2
        };
        assert_eq!(left(&[]), [70, 71, 72, 73, 74, 80]);
        assert_eq!(left(&[70]), [80]);
        assert_eq!(left(&[71, 72]), [80]);
        assert_eq!(left(&[73]), [80]);
        assert_eq!(left(&[74]), [80]);
        assert_eq!(left(&[80]), [70, 71, 72, 73, 74]);
    }

    /// The user's `systemd` is above the desktop's terminals and takes in what a closed one left.
    #[test]
    fn a_terminal_under_the_systems_own_hides_nothing_beside_it() {
        let closed = "500.9:3:/h/bin";
        let left = |adopter: &str| {
            let named = |name: &str, process| Sample {
                name: name.into(),
                ..process
            };
            let table = [
                named(adopter, process(60, 1)),
                keyed(70, 60, closed),
                // A multiplexer it took in too, a terminal open there; and the desktop's.
                keyed(71, 60, closed),
                Sample {
                    terminal: true,
                    ..keyed(72, 71, closed)
                },
                named("gnome-terminal-server", process(80, 60)),
                Sample {
                    terminal: true,
                    ..process(81, 80)
                },
            ];
            found(&table).2
        };
        assert_eq!(left("systemd"), [70]);
        assert_eq!(left("launchd"), [70]);
        assert_eq!(left("dtach"), Vec::<i32>::new());
    }

    #[test]
    fn what_a_process_started_is_all_that_is_under_it() {
        let table = [
            process(40, 42),
            process(41, 40),
            process(42, 41),
            process(43, 40),
            process(44, 1),
        ];
        let found = Found::among(&table, &HashMap::new(), &keys());
        // Once each, though the parents go round; itself never.
        assert_eq!(pids(&found.below(40)), [41, 42, 43]);
        assert_eq!(found.below(44), Vec::<&Sample>::new());

        // An agent first, wherever it is; the others stay as they were.
        let mut table = [40, 41, 42, 43].map(|pid| process(pid, 40));
        let order = |table: &[Sample]| {
            let found = Found::among(table, &HashMap::new(), &keys());
            found.below(40).iter().map(|p| p.pid).collect::<Vec<_>>()
        };
        assert_eq!(order(&table), [41, 42, 43]);
        table[3].name = "claude".into();
        assert_eq!(order(&table), [43, 41, 42]);
    }

    #[test]
    fn parents_that_go_round_are_each_taken_once() {
        // Nothing is known of what is above the closed terminal's.
        let table = [
            keyed(40, 42, "500.9:3:/h/bin"),
            process(41, 40),
            process(42, 41),
            Sample {
                session: 10,
                ..process(11, 13)
            },
            process(12, 11),
            process(13, 12),
        ];
        assert_eq!(found(&table), (vec![11, 12, 13], vec![], vec![]));
    }

    fn using(pid: i32, cpu_ms: u64, memory: u64) -> Sample {
        Sample {
            cpu: Duration::from_millis(cpu_ms),
            memory,
            ..process(pid, 1)
        }
    }

    /// `meter`'s measure of terminal 1's `one`, terminal 2's `two` and the left `left`, `ms` after
    /// `start`.
    fn measure(
        meter: &mut Meter,
        (start, ms): (Instant, u64),
        [one, two, left]: [&[Sample]; 3],
    ) -> (Vec<(u32, Sum)>, Sum) {
        let table: Vec<Sample> = [one, two, left].concat();
        let found = Found {
            terminals: HashMap::from([(1, one.iter().collect()), (2, two.iter().collect())]),
            left: left.iter().collect(),
            ..Found::default()
        };
        meter.measure(&table, &found, start + Duration::from_millis(ms))
    }

    #[test]
    fn cpu_is_unknown_until_two_samples_and_the_sums_count_what_is_known() {
        let mut meter = Meter::default();
        let start = Instant::now();
        let first = [using(10, 5000, 7), using(11, 0, 3)];
        let (terminals, left) = measure(&mut meter, (start, 0), [&first, &[], &[]]);
        let one = &terminals.iter().find(|(id, _)| *id == 1).unwrap().1;
        assert_eq!((one.cpu, one.memory, one.more), (None, 10, 0));
        assert_eq!(
            one.processes.iter().map(|p| p.cpu).collect::<Vec<_>>(),
            [None, None]
        );
        assert_eq!((left.cpu, left.memory), (None, 0));

        // Two seconds later: 1.5 cores and nothing; one new, and one whose pid is used again.
        let again = Sample {
            started: 99,
            ..using(11, 400, 3)
        };
        let next = [using(10, 8000, 7), again, using(12, 900, 1)];
        let (terminals, _) = measure(&mut meter, (start, 2000), [&next, &[], &[]]);
        assert_eq!(terminals[0].0, 1);
        let one = &terminals[0].1;
        assert_eq!((one.cpu, one.memory), (Some(1500), 11));
        let cpus: Vec<_> = one.processes.iter().map(|p| (p.pid, p.cpu)).collect();
        assert_eq!(cpus, [(10, Some(1500)), (11, None), (12, None)]);

        // Read again at the same moment: unknown, never a division by nothing. Then less time than
        // before (a counter gone back): nothing used.
        let (terminals, _) = measure(&mut meter, (start, 2000), [&next, &[], &[]]);
        assert_eq!(terminals[0].1.cpu, None);
        let (terminals, _) = measure(&mut meter, (start, 3000), [&[using(10, 1, 7)], &[], &[]]);
        assert_eq!(terminals[0].1.cpu, Some(0));
    }

    #[test]
    fn the_busiest_terminal_goes_first_and_small_changes_move_nothing() {
        let mut meter = Meter::default();
        let start = Instant::now();
        let mut order = |ms, one: u64, two: u64| {
            let (one, two) = ([using(10, one, 1)], [using(20, two, 5)]);
            let (terminals, _) = measure(&mut meter, (start, ms), [&one, &two, &[]]);
            terminals.iter().map(|(id, _)| *id).collect::<Vec<_>>()
        };
        // By memory at first.
        assert_eq!(order(0, 0, 0), [2, 1]);
        assert_eq!(order(1000, 50, 0), [2, 1]);
        assert_eq!(order(2000, 101, 0), [1, 2]);
        assert_eq!(order(3000, 101, 50), [1, 2]);
        assert_eq!(order(4000, 101, 101), [2, 1]);
    }

    #[test]
    fn processes_past_the_cap_are_counted_and_summed() {
        let mut meter = Meter::default();
        let many =
            |n: usize| -> Vec<Sample> { (0..n).map(|i| using(1000 + i as i32, 0, 1)).collect() };
        let at = (Instant::now(), 0);
        let (one, left) = (many(PROCESSES + 3), many(LEFT + 2));
        let (terminals, left) = measure(&mut meter, at, [&one, &many(PROCESSES), &left]);
        assert_eq!(terminals[0].0, 1);
        assert_eq!(terminals[0].1.processes.len(), PROCESSES);
        assert_eq!((terminals[0].1.more, terminals[0].1.memory), (3, 103));
        assert_eq!(terminals[1].1.more, 0);
        assert_eq!((left.processes.len(), left.more), (LEFT, 2));
    }

    #[test]
    fn no_row_stays_under_one_it_clearly_passes_and_a_settled_order_stays() {
        // `(name, cpu)`, all of the same memory.
        let arranged = |items: &[(char, u32)], before: &str| {
            let mut items = items.to_vec();
            let before: Vec<char> = before.chars().collect();
            arrange(&mut items, &before, |i| i.0, |i| (Some(i.1), 1));
            items.iter().map(|i| i.0).collect::<String>()
        };
        // Each only a little over the one above it.
        let drift = [('a', 100), ('b', 120), ('c', 140), ('d', 160), ('e', 180)];
        assert_eq!(arranged(&drift, "abcde"), "deabc");
        assert_eq!(arranged(&drift, "deabc"), "deabc");
        // Exactly a twentieth of a core more is not clearly more.
        assert_eq!(arranged(&[('a', 0), ('b', 50)], "ab"), "ab");
        assert_eq!(arranged(&[('a', 0), ('b', 51)], "ab"), "ba");
        // New ones come after those known.
        assert_eq!(arranged(&[('x', 1), ('a', 1)], "a"), "ax");
    }
}

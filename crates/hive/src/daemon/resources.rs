//! The resources view (37.7, [`crate::resources`]): what the terminals' processes use, sent to an
//! app of the owner's while it shows them, and ending a process a closed terminal left behind.
//! Nothing of a process is ever logged.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hive_protocol::{Control, LeftProcess, MemoryKind, TerminalAgent, TerminalUse};

use super::{Session, State};
use crate::procs::{self, End, Sample};
use crate::resources::{Found, Id, Keys, Meter};
use crate::{adapter, projects};

/// How often the processes are read while an app shows them.
const EVERY: Duration = Duration::from_secs(2);
/// How soon after the first reading the second comes, which tells the CPU used between them.
const SECOND: Duration = Duration::from_millis(500);
/// How long a process gets to end by itself once asked, and to be gone once killed.
const GRACE: Duration = Duration::from_secs(2);
/// How often it is looked at meanwhile.
const POLL: Duration = Duration::from_millis(20);
/// Most characters of a left process's folder.
const CWD_LIMIT: usize = 1024;

const MEMORY: MemoryKind = match cfg!(target_os = "macos") {
    true => MemoryKind::Footprint,
    false => MemoryKind::Resident,
};

/// This service's terminals' keys, for the install of `bin_dir`.
pub(super) fn keys(bin_dir: &Path) -> Keys {
    let me = i32::try_from(std::process::id())
        .ok()
        .and_then(procs::sample);
    let inherited = std::env::var(procs::TERMINAL_KEY).ok();
    Keys::new(me.map(|p| (p.pid, p.started)), bin_dir, inherited)
}

/// Where the processes left behind run: their folder and the worktree holding it, looked for once
/// for each (listing the worktrees may run git).
type Places = HashMap<Id, (Option<String>, Option<String>)>;

impl State {
    /// Sends `session` its `resources` now and every [`EVERY`], until told to stop
    /// ([`Session::watch_resources`]).
    pub(super) fn watch_resources(self: &Arc<Self>, session: &Arc<Session>) {
        if !self.table.available() {
            let none = Control::Resources {
                available: false,
                memory: MEMORY,
                terminals: Vec::new(),
                left: Vec::new(),
                left_more: 0,
            };
            return self.reply(session, 0, &none);
        }
        let state = self.clone();
        // Weak: the session holds its task.
        let to = Arc::downgrade(session);
        let task = tokio::spawn(async move {
            let (mut meter, mut places) = (Meter::default(), Places::new());
            let mut wait = SECOND;
            while let Some(session) = to.upgrade() {
                let message = state.resources(&session, &mut meter, &mut places).await;
                state.reply(&session, 0, &message);
                drop(session);
                tokio::time::sleep(wait).await;
                wait = EVERY;
            }
        });
        session.watch_resources(Some(task));
    }

    /// The process table and the sessions of the terminals open before or after it was read: one
    /// opened or closed meanwhile is live, so none of its processes is taken for a left one, and
    /// no terminal waits for the reading.
    async fn table(&self) -> (Vec<Sample>, HashMap<u32, i32>) {
        let mut live = self.live().await;
        let table = tokio::task::block_in_place(|| self.table.read());
        live.extend(self.live().await);
        (table, live)
    }

    /// The open terminals (those held for their Undo too) and their sessions.
    async fn live(&self) -> HashMap<u32, i32> {
        let terminals = self.terminals.lock().await;
        terminals.iter().map(|(id, t)| (*id, t.session)).collect()
    }

    /// What the terminals use now, for the owner's `session`.
    async fn resources(
        &self,
        session: &Session,
        meter: &mut Meter,
        places: &mut Places,
    ) -> Control {
        let (table, live) = self.table().await;
        let found = Found::new(&table, &live, &self.terminal_keys);
        let (used, left) = meter.measure(&table, &found, Instant::now());

        let listed = self.listed().clone();
        let mut agents: HashMap<u32, TerminalAgent> = HashMap::new();
        {
            let all = self.agents.lock().await;
            let mut all: Vec<_> = all.iter().collect();
            // Of several in one terminal, always the same one.
            all.sort_by_key(|(id, _)| *id);
            for (id, agent) in all {
                let (id, title) = (id.clone(), agent.title.clone());
                let of = agents.entry(agent.channel);
                of.or_insert(TerminalAgent { id, title });
            }
        }
        let mine = self.login_of(session);
        let mut terminals = Vec::new();
        for (id, sum) in used {
            // Not a closed one held for its Undo (36.20): it is out of every list.
            let Some(terminal) = listed.get(&id).filter(|_| !self.holds.has(id)) else {
                continue;
            };
            terminals.push(TerminalUse {
                id,
                cwd: terminal.cwd.clone(),
                worktree: terminal.worktree.clone(),
                opener: (terminal.opener != mine).then(|| terminal.opener_name.clone()),
                agent: agents.remove(&id),
                cpu: sum.cpu,
                memory: sum.memory,
                processes: sum.processes,
                more: sum.more,
            });
        }

        let ids: Vec<Id> = (left.processes.iter())
            .map(|p| (p.pid.cast_signed(), p.started))
            .collect();
        places.retain(|id, _| ids.contains(id));
        if ids.iter().any(|id| !places.contains_key(id)) {
            tokio::task::block_in_place(|| {
                let projects = self.projects.list();
                for id in ids {
                    places.entry(id).or_insert_with(|| {
                        let cwd = procs::cwd(self.procs(), id.0);
                        let cwd = cwd.map(|cwd| cwd.to_string_lossy().into_owned());
                        let place = cwd.as_deref().and_then(|c| projects::place(&projects, c));
                        let shown = cwd.map(|cwd| adapter::clip(&cwd, CWD_LIMIT));
                        (shown, place.map(|(_, worktree)| worktree))
                    });
                }
            });
        }
        let left_more = left.more;
        let left = left.processes.into_iter().map(|process| {
            let place = places.get(&(process.pid.cast_signed(), process.started));
            let (cwd, worktree) = place.cloned().unwrap_or_default();
            LeftProcess {
                process,
                cwd,
                worktree,
            }
        });
        Control::Resources {
            available: true,
            memory: MEMORY,
            terminals,
            left: left.collect(),
            left_more,
        }
    }

    /// `session`'s `end_process`, off the frame loop, answered by `process_ended`.
    pub(super) fn end_process(self: &Arc<Self>, session: &Arc<Session>, pid: u32, started: u64) {
        let (state, to) = (self.clone(), session.clone());
        session.spawn(async move {
            let process = (i32::try_from(pid).unwrap_or(0), started);
            let error = state.end_left(process, GRACE).await.err();
            let message = Control::ProcessEnded {
                pid,
                started,
                error,
            };
            state.reply(&to, 0, &message);
        });
    }

    /// Ends the left process `process`: asked, then killed past `grace`. `Ok` once it is gone,
    /// whoever ended it.
    async fn end_left(&self, process: Id, grace: Duration) -> Result<(), String> {
        for how in [End::Ask, End::Kill] {
            self.signal_left(process, how).await?;
            if self.gone(process, grace).await {
                return Ok(());
            }
        }
        Err("It is still running, even after it was killed".to_owned())
    }

    /// Signals `process` when, at this moment, it is the same process, this user's and left
    /// behind by a closed terminal ([`Found`]); one that is gone needs nothing.
    async fn signal_left(&self, process: Id, how: End) -> Result<(), String> {
        let (table, live) = self.table().await;
        let found = Found::new(&table, &live, &self.terminal_keys);
        let same = |p: &Sample| (p.pid, p.started) == process;
        if !found.left.iter().any(|p| same(p)) {
            return match table.iter().any(same) {
                true => Err("It is not a process that a closed terminal left behind".to_owned()),
                false => Ok(()),
            };
        }
        // Once more: reading them all took a moment, and its pid may be another's by now.
        if !self.runs(process) {
            return Ok(());
        }
        match self.table.end(process.0, how) {
            // Gone meanwhile: nothing to end.
            Err(_) if !self.runs(process) => Ok(()),
            Err(err) => Err(format!("The system refused: {err}")),
            Ok(()) => Ok(()),
        }
    }

    fn runs(&self, (pid, started): Id) -> bool {
        self.table.one(pid).is_some_and(|p| p.started == started)
    }

    /// Whether `process` is gone within `wait`.
    async fn gone(&self, process: Id, wait: Duration) -> bool {
        let over = async {
            while self.runs(process) {
                tokio::time::sleep(POLL).await;
            }
        };
        tokio::time::timeout(wait, over).await.is_ok()
    }
}

#[cfg(unix)]
#[cfg(test)]
pub(super) mod tests;

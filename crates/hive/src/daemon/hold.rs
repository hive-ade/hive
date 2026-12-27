//! A closed terminal held for a while, so its tab's close can be undone (36.20). Its processes
//! run on and its output still goes to its app, which acknowledges it (9.19's flow control, so
//! a flood waits as for an open tab); every list, count and alert is without it. Undo is the
//! app's `attach_terminal`, as for a terminal a dropped connection left (26.16). It ends as a
//! closed one once [`HOLD`] is over, when its session holds more than [`MAX_HELD`], when that
//! session ends (quit, drop, takeover), or when its worktree goes.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hive_protocol::Control;

use super::{Session, State};
use crate::procs;

/// How long a closed terminal is held.
pub(super) const HOLD: Duration = Duration::from_secs(8);

/// The most terminals one session holds at once: past it, the oldest ends. Per session, so a
/// teammate's closes never end the owner's.
pub(super) const MAX_HELD: usize = 10;

struct Held {
    terminal: u32,
    session: u64,
    until: Instant,
    /// Its time is over: it is ending, and can no longer be taken back.
    ending: bool,
    /// Its shell exited by itself meanwhile, with this code: told once it is taken back or over.
    exited: Option<Option<i32>>,
}

/// A held terminal that is over: to end, or, `exited` by itself with that code, to tell so.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Over {
    terminal: u32,
    exited: Option<Option<i32>>,
}

/// A held terminal taken back.
#[derive(Debug, PartialEq, Eq)]
enum Undone {
    Running,
    /// Its shell exited meanwhile, with this code.
    Exited(Option<i32>),
}

/// The terminals held, in the order they were closed.
#[derive(Default)]
pub(super) struct Holds(Mutex<Vec<Held>>);

impl Holds {
    fn lock(&self) -> MutexGuard<'_, Vec<Held>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `terminal` is held, or ending after it was: out of every list, and silent.
    pub(super) fn has(&self, terminal: u32) -> bool {
        self.lock().iter().any(|h| h.terminal == terminal)
    }

    /// Those held or ending.
    fn all(&self) -> Vec<u32> {
        self.lock().iter().map(|h| h.terminal).collect()
    }

    /// Whether `terminal`, held, is ending: `None` when it is not held.
    fn ending(&self, terminal: u32) -> Option<bool> {
        let held = self.lock();
        let held = held.iter().find(|h| h.terminal == terminal);
        held.map(|h| h.ending)
    }

    /// Holds `terminal`, which is not, for `session` from `now`: the oldest of the session's
    /// past [`MAX_HELD`], now over.
    fn hold(&self, terminal: u32, session: u64, now: Instant) -> Vec<Over> {
        let mut held = self.lock();
        held.push(Held {
            terminal,
            session,
            until: now + HOLD,
            ending: false,
            exited: None,
        });
        let mine = held.iter().filter(|h| h.session == session && !h.ending);
        let mine: Vec<u32> = mine.map(|h| h.terminal).collect();
        let past = mine.len().saturating_sub(MAX_HELD);
        end(&mut held, |h| mine[..past].contains(&h.terminal))
    }

    /// Takes `terminal` back; `None` when it is not held any more.
    fn undo(&self, terminal: u32) -> Option<Undone> {
        let mut held = self.lock();
        let at = held
            .iter()
            .position(|h| h.terminal == terminal && !h.ending)?;
        Some(
            held.remove(at)
                .exited
                .map_or(Undone::Running, Undone::Exited),
        )
    }

    /// `terminal`'s shell exited with `code`: true when it is held, which keeps the code for
    /// its Undo; else it is held no more.
    pub(super) fn exited(&self, terminal: u32, code: Option<i32>) -> bool {
        let mut held = self.lock();
        let waiting = held
            .iter_mut()
            .find(|h| h.terminal == terminal && !h.ending);
        let waits = waiting.map(|h| h.exited = Some(code)).is_some();
        held.retain(|h| waits || h.terminal != terminal);
        waits
    }

    /// Those whose time is over at `now`.
    fn due(&self, now: Instant) -> Vec<Over> {
        end(&mut self.lock(), |h| h.until <= now)
    }

    /// Those of `session`, which ended: over now.
    pub(super) fn left(&self, session: u64) -> Vec<Over> {
        end(&mut self.lock(), |h| h.session == session)
    }

    /// Those of `terminals`: over now.
    pub(super) fn over(&self, terminals: &[u32]) -> Vec<Over> {
        end(&mut self.lock(), |h| terminals.contains(&h.terminal))
    }

    /// Those of `terminals`: over now, and which of `terminals` are ending, these and those that
    /// were already. One taken back meanwhile is in neither.
    fn ended(&self, terminals: &[u32]) -> (Vec<Over>, Vec<u32>) {
        let mut held = self.lock();
        let over = end(&mut held, |h| terminals.contains(&h.terminal));
        let ending = held.iter().filter(|h| h.ending).map(|h| h.terminal);
        let ending = ending.filter(|t| terminals.contains(t)).collect();
        (over, ending)
    }
}

#[cfg(test)]
impl Holds {
    /// Holds `terminal`, for other modules' tests.
    pub(super) fn keep(&self, terminal: u32) {
        self.hold(terminal, 0, Instant::now());
    }

    /// Takes `terminal` back.
    pub(super) fn give(&self, terminal: u32) {
        self.undo(terminal);
    }
}

/// Those of `held` that `are` over: ending from now on, or forgotten when their shell exited
/// already.
fn end(held: &mut Vec<Held>, are: impl Fn(&Held) -> bool) -> Vec<Over> {
    let mut over = Vec::new();
    for held in held.iter_mut().filter(|h| !h.ending && are(h)) {
        held.ending = true;
        over.push(Over {
            terminal: held.terminal,
            exited: held.exited,
        });
    }
    held.retain(|h| !h.ending || h.exited.is_none());
    over
}

impl State {
    /// `session`'s `hold_terminal` on its `channel`: its terminal is held for [`HOLD`], and it
    /// is told so (`terminal_held`); false for one that is not open, not its own (one it only
    /// watches is its opener's to close) or ending already.
    pub(super) async fn hold_terminal(self: &Arc<Self>, session: &Session, channel: u32) {
        let own = |terminal: &u32| session.channels().maps(*terminal);
        let held = match session.terminal_of(channel).filter(own) {
            Some(terminal) => self.hold(session, terminal, Instant::now()).await,
            None => false,
        };
        self.reply(session, channel, &Control::TerminalHeld { held });
    }

    async fn hold(self: &Arc<Self>, session: &Session, terminal: u32, now: Instant) -> bool {
        let terminals = self.terminals.lock().await;
        if !terminals.contains_key(&terminal) {
            return false;
        }
        // Only taken back under this lock: one held already keeps its time.
        let mut agents = self.agents.lock().await;
        if let Some(ending) = self.holds.ending(terminal) {
            return !ending;
        }
        for (id, agent) in agents.iter_mut().filter(|(_, a)| a.channel == terminal) {
            agent.leave_groups();
            let id = id.clone();
            self.to_app(terminal, &Control::AgentRemoved { id }).await;
        }
        let past = self.holds.hold(terminal, session.id, now);
        // Timed in a task of its own, whatever becomes of the session's.
        let state = self.clone();
        tokio::spawn(async move {
            state.end_held(past).await;
            tokio::time::sleep_until((now + HOLD).into()).await;
            state.end_held(state.holds.due(now + HOLD)).await;
        });
        drop(terminals);
        for session in self.apps.all() {
            self.watch_over(&session, terminal);
        }
        // Driven by another app (29.14b): its output comes back here, once nobody watches it and
        // so can take it back.
        if !self.drives(session, terminal) {
            self.give_back_now(terminal);
        }
        self.owned_changed(&agents).await;
        drop(agents);
        self.terminals_changed().await;
        true
    }

    /// `session`'s `attach_terminal` on its `channel`, when it names a held terminal: taken
    /// back, its agents told again (without an alert), its exit if its shell ended meanwhile.
    /// False when it names none. For one ending already nothing is done: its exit follows.
    pub(super) async fn undo_close(&self, session: &Session, channel: u32) -> bool {
        let held = |t: &u32| session.channels().maps(*t) && self.holds.has(*t);
        let Some(terminal) = session.terminal_of(channel).filter(held) else {
            return false;
        };
        let mut agents = self.agents.lock().await;
        match self.holds.undo(terminal) {
            Some(Undone::Running) => {
                for (id, agent) in agents.iter_mut().filter(|(_, a)| a.channel == terminal) {
                    self.regroup(id, agent, crate::hook::now_ms());
                    self.announce(id, agent).await;
                }
                self.owned_changed(&agents).await;
                drop(agents);
                self.terminals_changed().await;
            }
            Some(Undone::Exited(code)) => self.exit(terminal, code).await,
            None => {}
        }
        true
    }

    /// Ends the terminals `over`, each told first that it can no longer be taken back; the exit
    /// of one still running is reported by its pump.
    pub(super) async fn end_held(&self, over: Vec<Over>) {
        let mut running = Vec::new();
        for Over { terminal, exited } in over {
            for session in self.apps.all() {
                if let Some(channel) = session.channels().channel(terminal, false) {
                    self.reply(&session, channel, &Control::TerminalHeld { held: false });
                }
            }
            match exited {
                Some(code) => self.exit(terminal, code).await,
                None => running.push(terminal),
            }
        }
        if !running.is_empty() {
            self.end_terminals(&running).await;
        }
    }

    /// Ends the held terminals of the worktrees `going` and waits for them: a closed tab never
    /// keeps its worktree from being removed or renamed.
    pub(super) async fn end_held_in(self: &Arc<Self>, going: &[String]) {
        let there = self.held_in(going).await;
        self.end_now(&there).await;
    }

    /// The held terminals opened in one of the worktrees `going`, or with a process in one.
    async fn held_in(&self, going: &[String]) -> Vec<u32> {
        let held = self.holds.all();
        if held.is_empty() {
            return held;
        }
        let inside: HashSet<i32> = tokio::task::block_in_place(|| {
            let inside = |path: &String| procs::inside(procs::Source::System, Path::new(path));
            going.iter().flat_map(inside).map(|p| p.session).collect()
        });
        let terminals = self.terminals.lock().await;
        let opened = |terminal: &u32| {
            let listed = self.listed().get(terminal).cloned();
            listed
                .and_then(|t| t.worktree)
                .is_some_and(|w| going.contains(&w))
        };
        let works = |terminal: &u32| {
            let session = terminals.get(terminal).map(|t| t.session);
            session.is_some_and(|session| inside.contains(&session))
        };
        let there = held.into_iter().filter(|t| opened(t) || works(t));
        there.collect()
    }

    /// Ends those of `terminals` still held, and waits for them and for those ending already. In
    /// a task of its own: once one is marked as ending nothing else ends it, and the request
    /// that asked may stop with its session.
    async fn end_now(self: &Arc<Self>, terminals: &[u32]) {
        let state = self.clone();
        let (over, ending) = self.holds.ended(terminals);
        let task = tokio::spawn(async move {
            state.end_held(over).await;
            state.end_terminals(&ending).await;
        });
        let _ = task.await;
    }
}

#[cfg(unix)]
#[cfg(test)]
mod tests {
    use super::super::{test_app, test_guest, test_state, test_state_with};
    use super::*;
    use crate::adapter::{Adapter, ClaudeCode};
    use crate::states::Agent;
    use crate::{terminal, watch};
    use hive_protocol::multiplayer::SharedTerminal;
    use hive_protocol::{Frame, ShareRole};
    use tokio::sync::mpsc;

    fn over(terminal: u32, exited: Option<Option<i32>>) -> Over {
        Over { terminal, exited }
    }

    #[test]
    fn a_held_terminal_is_over_once_its_time_is_and_not_before() {
        let holds = Holds::default();
        let now = Instant::now();
        assert!(!holds.has(1));
        assert_eq!(holds.ending(1), None);
        assert_eq!(holds.hold(1, 7, now), []);
        assert!(holds.has(1) && !holds.has(2));
        assert_eq!(holds.ending(1), Some(false));
        assert_eq!(holds.due(now + HOLD - Duration::from_millis(1)), []);
        assert_eq!(holds.due(now + HOLD), [over(1, None)]);
        // Ending: told once, never taken back nor held again, silent until its shell exits.
        assert_eq!(holds.due(now + HOLD), []);
        assert_eq!(holds.undo(1), None);
        assert_eq!(holds.ending(1), Some(true));
        assert!(holds.has(1));
        assert!(!holds.exited(1, Some(0)));
        assert!(!holds.has(1));
    }

    #[test]
    fn a_terminal_taken_back_is_held_no_more_and_one_closed_again_has_its_whole_time() {
        let holds = Holds::default();
        let now = Instant::now();
        holds.hold(1, 7, now);
        holds.hold(2, 7, now);
        assert_eq!(holds.undo(1), Some(Undone::Running));
        assert!(!holds.has(1) && holds.has(2));
        assert_eq!(holds.undo(1), None);
        holds.hold(1, 7, now + Duration::from_secs(4));
        assert_eq!(holds.due(now + HOLD), [over(2, None)]);
        // A shell that exits in an open tab is no concern of the others'.
        assert!(!holds.exited(3, None));
        assert_eq!(holds.all(), [2, 1]);
    }

    #[test]
    fn a_shell_that_exits_while_held_keeps_its_code_for_the_undo_or_the_end() {
        let holds = Holds::default();
        let now = Instant::now();
        for id in [1, 2, 3] {
            holds.hold(id, 7, now);
        }
        assert!(holds.exited(1, Some(3)));
        assert!(holds.exited(2, None));
        assert_eq!(holds.undo(1), Some(Undone::Exited(Some(3))));
        // The exited one is forgotten at once; the running one waits for its exit.
        assert_eq!(holds.due(now + HOLD), [over(2, Some(None)), over(3, None)]);
        assert_eq!(holds.all(), [3]);
    }

    #[test]
    fn past_the_cap_the_oldest_of_that_session_ends() {
        let holds = Holds::default();
        let now = Instant::now();
        holds.hold(100, 8, now);
        for id in 1..=MAX_HELD as u32 {
            assert_eq!(holds.hold(id, 7, now), []);
        }
        assert_eq!(holds.hold(50, 7, now), [over(1, None)]);
        // Those ending are not counted, nor another session's.
        assert_eq!(holds.hold(51, 7, now), [over(2, None)]);
        assert_eq!(holds.hold(101, 8, now), []);
        assert_eq!(holds.left(8), [over(100, None), over(101, None)]);
        assert_eq!(holds.over(&[3, 50, 99]), [over(3, None), over(50, None)]);
        // With those ending already; not one exited, nor one not asked for.
        holds.exited(4, None);
        let ended = holds.ended(&[3, 4, 5, 99]);
        assert_eq!(
            ended,
            (vec![over(4, Some(None)), over(5, None)], vec![3, 5])
        );
    }

    /// The owner's app on a test service with the terminal 5 on its channel 5: `sleep`, leading
    /// its own session in the folder `cwd`, listed in the worktree `worktree`, its agent `s`
    /// working.
    async fn opened(
        state: &Arc<State>,
        session: &Session,
        (cwd, worktree): (&Path, &str),
    ) -> tokio::task::JoinHandle<()> {
        let (pty, pts) = terminal::open_pty().unwrap();
        let sleep = pty_process::Command::new("sleep").arg("60");
        let mut child = sleep.current_dir(cwd).spawn(pts).unwrap();
        let terminal = terminal::Terminal {
            session: i32::try_from(child.id().unwrap()).unwrap(),
            watch: watch::Watch::default(),
            last_output: terminal::LastOutput::new(),
            claude_dir: None,
        };
        state.terminals.lock().await.insert(5, terminal);
        let output = terminal::Output::new(5, session.terminal.clone(), true);
        state.inputs().insert(5, (terminal::typing().0, output));
        session.channels().map(5, 5);
        let entry = SharedTerminal {
            id: 5,
            opener: "alice".into(),
            opener_name: "Alice".into(),
            driver: "alice".into(),
            driver_name: "Alice".into(),
            cwd: cwd.display().to_string(),
            worktree: Some(worktree.into()),
            cols: 80,
            rows: 24,
            account: "Default".into(),
        };
        state.listed().insert(5, entry);
        state.opened_by(5, session);
        let place = hive_protocol::KeptTerminal {
            channel: 5,
            cwd: "/r".into(),
            worktree: None,
            account: String::new(),
            offset: 0,
        };
        state.kept().insert(5, place);
        let mut agent = Agent::working(5, Instant::now());
        agent.cwd = Some("/r".into());
        agent.title = Some("fix the login".into());
        agent.cache = Some(CACHE);
        state.agents.lock().await.insert("s".into(), agent);
        // Reaped as its pump does.
        tokio::spawn(async move {
            let _ = child.wait().await;
            drop(pty);
        })
    }

    async fn ended(shell: tokio::task::JoinHandle<()>) {
        let ended = tokio::time::timeout(Duration::from_secs(10), shell).await;
        assert!(ended.is_ok(), "still running");
    }

    /// The types of the messages `rx` has, by channel.
    fn told(rx: &mut mpsc::UnboundedReceiver<Frame>) -> Vec<(u32, Control)> {
        let mut told = Vec::new();
        while let Ok(frame) = rx.try_recv() {
            told.push((frame.channel, frame.to_control().unwrap()));
        }
        told
    }

    const HELD: (u32, Control) = (5, Control::TerminalHeld { held: true });
    const CACHE: hive_protocol::PromptCache = hive_protocol::PromptCache {
        expires_at: None,
        recache_tokens: Some(9),
    };
    const NOT_HELD: (u32, Control) = (5, Control::TerminalHeld { held: false });

    fn removed() -> (u32, Control) {
        (5, Control::AgentRemoved { id: "s".into() })
    }

    /// 36.20: held, a terminal is in no list, its agents count for nothing and say nothing, its
    /// watchers are told it ended; Undo tells them all again, without an alert.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_held_terminal_is_silent_until_it_is_taken_back() {
        let dir = tempfile::tempdir().unwrap();
        let calls = crate::power::tests::Calls::default();
        let state = test_state_with(dir.path(), calls.power());
        let (alice, mut to_alice, _out) = test_app(&state, None);
        let (other, mut to_other, _other_out) = test_app(&state, None);
        let _shell = opened(&state, &alice, (dir.path(), "/r")).await;
        // A `claude` in it is working, in the worktree of a subagent.
        state.owned_changed(&*state.agents.lock().await).await;
        assert_eq!(calls.taken(), [true]);
        // The sessions the app opens again at its next start.
        let saved = || std::fs::read_to_string(&state.restore.file).unwrap_or_default();
        state.save_open().await;
        assert!(saved().contains("/r"), "{}", saved());
        std::fs::remove_file(&state.restore.file).unwrap();
        state.watch_terminal(&other, 9, (5, 0));
        assert_eq!(state.terminals_for(&other).len(), 1);
        told(&mut to_alice);
        told(&mut to_other);

        state.hold_terminal(&alice, 5).await;
        assert_eq!(told(&mut to_alice), [removed(), HELD]);
        assert_eq!(
            told(&mut to_other),
            [
                (9, Control::AgentRemoved { id: "s".into() }),
                (9, Control::TerminalExited { code: None })
            ]
        );
        assert_eq!(calls.taken(), [true, false]);
        assert!(state.terminals_for(&other).is_empty());
        state.watch_terminal(&other, 9, (5, 0));
        let not_open = Control::Error {
            message: "terminal 5 is not open".into(),
        };
        assert_eq!(told(&mut to_other), [(9, not_open)]);
        // Nothing of its agents, whoever asks; only its badge goes on, for its tab.
        {
            let agents = state.agents.lock().await;
            assert!(state.listed_agents(&agents).is_empty());
            state.agent_out(&agents["s"], &agents["s"].message("s"), None);
        }
        state.snapshot().await;
        state.snapshot_for(&alice).await;
        state.save_open().await;
        assert!(!saved().contains("/r"), "{}", saved());
        state.to_app(5, &Control::UnhookedAgent).await;
        let badge = Control::Badge { text: "7".into() };
        state.to_app(5, &badge).await;
        let mut heard = told(&mut to_alice);
        heard.retain(|(_, m)| !matches!(m, Control::SubagentWorktrees { .. }));
        assert_eq!(heard, [(5, badge)]);
        told(&mut to_other);

        // Closed again: held already, and it keeps its time.
        let until = state.holds.lock()[0].until;
        state.hold_terminal(&alice, 5).await;
        assert_eq!(told(&mut to_alice), [HELD]);
        assert_eq!(state.holds.lock()[0].until, until);
        // Only its own app takes it back.
        state.attach(&other, 5, 0).await;
        let not_kept = Control::Error {
            message: "terminal 5 is not kept".into(),
        };
        assert_eq!(told(&mut to_other), [(5, not_kept)]);
        assert!(state.holds.has(5));
        state.attach(&alice, 5, 0).await;
        assert!(!state.holds.has(5));
        let back = told(&mut to_alice);
        assert!(
            matches!(
                &back[..],
                [
                    (5, Control::AgentDetected { .. }),
                    (
                        5,
                        Control::AgentState {
                            notify: false,
                            alert: None,
                            ..
                        }
                    ),
                    (5, Control::AgentTitle { .. }),
                    (
                        5,
                        Control::AgentCache {
                            cache: Some(CACHE),
                            ..
                        }
                    )
                ]
            ),
            "{back:?}"
        );
        assert_eq!(calls.taken(), [true, false, true]);
        assert_eq!(state.terminals_for(&other).len(), 1);
        state.save_open().await;
        assert!(saved().contains("/r"), "{}", saved());
        // Nothing is left to take back: an ordinary attach, which it needs none of.
        state.attach(&alice, 5, 0).await;
        assert_eq!(told(&mut to_alice), []);
    }

    /// 36.20 with what alerts by itself (36.9, 36.11, 17.25): a held terminal's agent is in no
    /// group, its reminder waits and its terminal's own alerts are dropped; Undo tells the agent
    /// with all it had, and its reminder comes then.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_held_agent_alerts_nothing_and_comes_back_with_what_it_had() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let (alice, mut to_alice, _out) = test_app(&state, None);
        let _shell = opened(&state, &alice, (dir.path(), "/r")).await;
        let log = dir.path().join("s.jsonl");
        let turn = r#"{"type":"assistant","message":{"model":"claude-opus-5","usage":{"input_tokens":7,"output_tokens":2}}}"#;
        std::fs::write(&log, format!("{turn}\n")).unwrap();
        // Another agent stopped with it, whose terminal stays open.
        let raw = serde_json::json!({"error": "rate_limit", "effort": {"level": "high"}});
        let failed = ClaudeCode.translate("StopFailure", Some("5".into()), raw);
        let mut near = Agent::working(6, Instant::now());
        let now_ms = crate::hook::now_ms();
        let at_ms = now_ms + 60_000;
        let usage = {
            let mut agents = state.agents.lock().await;
            let agent = agents.get_mut("s").unwrap();
            for (id, agent) in [("s", &mut *agent), ("near", &mut near)] {
                agent.clock(Instant::now(), now_ms);
                let stopped = agent.apply(id, &failed, 1, Instant::now(), &|_| None);
                state.agent_changed(agent, &stopped.unwrap());
            }
            let usage = agent.usage.read("s", &[dir.path().to_owned()], &log);
            (5, usage.unwrap())
        };
        let mark = hive_protocol::AgentMark::Remind { at_ms };
        state.mark_agent(&alice, "s", mark, now_ms).await.unwrap();
        // Its state as last sent: all of it, and no alert.
        let had = told(&mut to_alice).pop().unwrap();
        assert!(
            matches!(
                &had.1,
                Control::AgentState { stop: Some(_), failed: true, remind_at: Some(at), alert: None, .. }
                    if *at == at_ms
            ),
            "{had:?}"
        );

        state.hold_terminal(&alice, 5).await;
        assert_eq!(told(&mut to_alice), [removed(), HELD]);
        assert!(state.agents.lock().await["s"].group(&None).is_none());
        let done = crate::osc::Alert::Finished {
            exit: Some(0),
            took: HOLD,
        };
        state.terminal_alert(5, &done, false);
        state.remind(&mut *state.agents.lock().await, at_ms);
        let keep = hive_protocol::AgentMark::Keep;
        let refused = state.mark_agent(&alice, "s", keep, now_ms).await;
        assert!(refused.is_err());
        assert_eq!(told(&mut to_alice), []);

        state.attach(&alice, 5, 0).await;
        let back = told(&mut to_alice);
        assert!(matches!(back[0], (5, Control::AgentDetected { .. })));
        assert_eq!(back[1], had);
        assert!(matches!(back[2], (5, Control::AgentTitle { .. })));
        assert!(back.contains(&usage), "{back:?}");
        assert!(matches!(
            back.last(),
            Some((5, Control::AgentCache { cache: Some(_), .. }))
        ));
        state.terminal_alert(5, &done, false);
        state.remind(&mut *state.agents.lock().await, at_ms);
        let told = told(&mut to_alice);
        assert!(
            matches!(
                &told[..],
                [
                    (5, Control::CommandFinished { .. }),
                    (
                        5,
                        Control::AgentState {
                            alert: Some(_),
                            notify: true,
                            ..
                        }
                    )
                ]
            ),
            "{told:?}"
        );
    }

    /// The subagents' worktrees (#22): a held terminal's agents own none, and one opened in such
    /// a worktree no longer makes it the human's.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_held_terminal_counts_for_no_subagents_worktree() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let mut agent = Agent::working(5, Instant::now());
        agent.project = Some("/r".into());
        agent.worktree = Some("/r".into());
        let start = hive_protocol::AgentEvent {
            provider: "claude-code".into(),
            terminal_id: Some("5".into()),
            session_id: Some("s".into()),
            subagent: Some(hive_protocol::Subagent {
                id: "a".into(),
                agent_type: None,
                teammate_name: None,
            }),
            cwd: Some("/r/w".into()),
            kind: hive_protocol::EventKind::SubagentStarted,
            activity: None,
            asks: None,
            raw: serde_json::Value::Null,
        };
        agent.apply("s", &start, 0, Instant::now(), &|cwd| Some(cwd.to_owned()));
        let agents = std::collections::HashMap::from([("s".to_owned(), agent)]);
        let own = |terminal: u32| {
            let mut opened = state.terminal_worktrees.lock().unwrap();
            opened.insert(terminal, "/r/w".into());
        };
        let owned = || state.owned.lock().unwrap().clone();
        own(6);
        state.owned_changed(&agents).await;
        assert!(owned().is_empty(), "opened there by the human");
        state.holds.keep(6);
        state.owned_changed(&agents).await;
        assert_eq!(owned(), ["/r/w"]);
        state.holds.keep(5);
        state.owned_changed(&agents).await;
        assert!(owned().is_empty(), "its agent is held");
    }

    /// What is not an open terminal of the session's own is not held.
    #[tokio::test(flavor = "multi_thread")]
    async fn only_an_open_terminal_of_its_own_is_held() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let (alice, mut to_alice, _out) = test_app(&state, None);
        let (other, mut to_other, _other_out) = test_app(&state, None);
        let shell = opened(&state, &alice, (dir.path(), "/r")).await;
        for session in [&other, &alice] {
            state.hold_terminal(session, 6).await;
        }
        // Another app of the owner's cannot close it either.
        state.hold_terminal(&other, 5).await;
        let refused = (6, Control::TerminalHeld { held: false });
        assert_eq!(told(&mut to_other), [refused.clone(), NOT_HELD]);
        assert_eq!(told(&mut to_alice), [refused]);
        assert!(!state.holds.has(5) && !state.holds.has(6));
        // One that exited meanwhile, its exit on its way.
        let gone = state.terminals.lock().await.remove(&5).unwrap();
        state.hold_terminal(&alice, 5).await;
        assert_eq!(told(&mut to_alice), [NOT_HELD]);
        // One ending already.
        state.terminals.lock().await.insert(5, gone);
        state.hold_terminal(&alice, 5).await;
        assert_eq!(told(&mut to_alice), [removed(), HELD]);
        state.close(&alice, 5);
        ended(shell).await;
        state.hold_terminal(&alice, 5).await;
        assert_eq!(told(&mut to_alice), [NOT_HELD, NOT_HELD]);
        // Taking it back then does nothing: its exit follows.
        state.attach(&alice, 5, 0).await;
        assert_eq!(told(&mut to_alice), []);
        assert!(!state.holds.exited(5, None));
    }

    /// A held terminal whose shell exits by itself: Undo tells its exit, and so does its end.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_shell_that_exited_while_held_is_told_once_taken_back_or_over() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let (alice, mut to_alice, _out) = test_app(&state, None);
        let exit = |code| (5, Control::TerminalExited { code });
        for undone in [true, false] {
            let shell = opened(&state, &alice, (dir.path(), "/r")).await;
            state.hold_terminal(&alice, 5).await;
            state.terminals.lock().await.remove(&5);
            state.agents.lock().await.clear();
            assert!(state.holds.exited(5, Some(3)));
            assert_eq!(told(&mut to_alice), [removed(), HELD]);
            if undone {
                state.attach(&alice, 5, 0).await;
                assert_eq!(told(&mut to_alice), [exit(Some(3))]);
            } else {
                let due = state.holds.due(Instant::now() + HOLD);
                state.end_held(due).await;
                assert_eq!(told(&mut to_alice), [NOT_HELD, exit(Some(3))]);
            }
            assert!(!alice.channels().maps(5) && !state.holds.has(5));
            assert!(state.listed().is_empty());
            shell.abort();
        }
    }

    /// One another app drives (29.14b) comes back to its opener, whose app acknowledges it.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_terminal_another_app_drives_is_its_openers_again_once_held() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let (alice, _to_alice, _out) = test_app(&state, None);
        let (other, _to_other, _other_out) = test_app(&state, None);
        let _shell = opened(&state, &alice, (dir.path(), "/r")).await;
        state.watch_terminal(&other, 9, (5, 0));
        state.set_driver_now(5, &other).unwrap();
        assert!(!state.drives(&alice, 5));
        state.hold_terminal(&alice, 5).await;
        assert!(state.drives(&alice, 5) && state.holds.has(5));
        assert_eq!(other.spectating.channel_of(5), None);
    }

    /// The session's end (quit, drop, takeover) ends what it holds, without waiting for it; an
    /// app back meanwhile is not offered it.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_session_that_ends_takes_its_held_terminals_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let (alice, mut to_alice, _out) = test_app(&state, Some(Duration::from_secs(60)));
        let (other, _to_other, _other_out) = test_app(&state, Some(Duration::from_secs(60)));
        let shell = opened(&state, &alice, (dir.path(), "/r")).await;
        state.hold_terminal(&alice, 5).await;
        // Another's end is no end of it.
        state
            .unseat(&other, super::super::app::Ended::Dropped)
            .await;
        assert_eq!(state.holds.due(Instant::now()), []);
        state
            .unseat(&alice, super::super::app::Ended::Dropped)
            .await;
        assert_eq!(state.holds.undo(5), None);
        assert_eq!(state.terminals_kept(), None);
        ended(shell).await;
        assert_eq!(told(&mut to_alice)[..2], [removed(), HELD]);
    }

    /// The worktree it was opened in, or one its shell is in, goes: it ends first, waited for.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_held_terminals_of_a_worktree_that_goes_end_before_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::paths::canonical(dir.path()).unwrap();
        let (a, b) = (root.join("a"), root.join("b"));
        for folder in [&a, &b] {
            std::fs::create_dir(folder).unwrap();
        }
        let path = |folder: &Path| folder.display().to_string();
        let state = test_state(dir.path());
        let (alice, _to_alice, _out) = test_app(&state, None);
        for going in [&a, &b] {
            // Its shell in `a`, listed in `b`.
            let shell = opened(&state, &alice, (&a, &path(&b))).await;
            state.end_held_in(&[path(going)]).await;
            assert!(!shell.is_finished(), "an open tab's stays");
            state.hold_terminal(&alice, 5).await;
            state.end_held_in(&[path(&root.join("c"))]).await;
            assert!(!shell.is_finished(), "elsewhere");
            state.end_held_in(&[path(going)]).await;
            ended(shell).await;
            assert_eq!(state.holds.undo(5), None);
            assert!(!state.holds.exited(5, None));
        }
    }

    /// The request that ends it may stop with its session: it ends all the same.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_held_terminal_ending_for_a_request_that_stops_still_ends() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let (alice, _to_alice, _out) = test_app(&state, None);
        let shell = opened(&state, &alice, (dir.path(), "/r")).await;
        state.hold_terminal(&alice, 5).await;
        // Its processes cannot be ended until this is let go.
        let terminals = state.terminals.lock().await;
        let request = tokio::spawn({
            let state = state.clone();
            async move { state.end_now(&[5]).await }
        });
        let asked = Instant::now();
        while state.holds.ending(5) != Some(true) {
            assert!(asked.elapsed() < Duration::from_secs(5), "never ending");
            tokio::task::yield_now().await;
        }
        request.abort();
        assert!(request.await.unwrap_err().is_cancelled());
        drop(terminals);
        ended(shell).await;
        assert!(!state.holds.exited(5, None));
        assert!(state.holds.all().is_empty());
    }

    /// Taken back after it was found in the worktree, before it ends: it stays.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_terminal_taken_back_as_its_worktree_goes_is_not_ended() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let (alice, _to_alice, _out) = test_app(&state, None);
        let shell = opened(&state, &alice, (dir.path(), "/r")).await;
        state.hold_terminal(&alice, 5).await;
        let there = state.held_in(&["/r".into()]).await;
        assert_eq!(there, [5]);
        state.attach(&alice, 5, 0).await;
        state.end_now(&there).await;
        assert!(!state.holds.has(5) && !shell.is_finished());
        shell.abort();
    }

    /// A teammate holds and takes back only their own (29.13b).
    #[tokio::test(flavor = "multi_thread")]
    async fn a_teammate_holds_and_takes_back_their_own_terminal_only() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let (alice, _to_alice, _out) = test_app(&state, None);
        let (bob, mut to_bob, _bob_out) = test_guest(&state, ShareRole::Collaborator, None);
        let shell = opened(&state, &alice, (dir.path(), "/r")).await;
        state.hold_terminal(&bob, 5).await;
        assert!(!state.holds.has(5));
        state.hold_terminal(&alice, 5).await;
        state.attach(&bob, 5, 0).await;
        assert!(state.holds.has(5));
        told(&mut to_bob);
        shell.abort();
        // His own.
        alice.channels().unmap(5);
        state.holds.exited(5, None);
        state.holds.exited(5, None);
        state.holds.undo(5);
        let _shell = opened(&state, &bob, (dir.path(), "/r")).await;
        state.hold_terminal(&bob, 5).await;
        assert!(state.holds.has(5));
        assert_eq!(told(&mut to_bob).last(), Some(&HELD));
        state.snapshot_for(&bob).await;
        assert_eq!(told(&mut to_bob), []);
        state.attach(&bob, 5, 0).await;
        assert!(!state.holds.has(5));
        state.snapshot_for(&bob).await;
        assert!(!told(&mut to_bob).is_empty());
    }
}

//! The turn history and its restores (37.13), answered to the owner's apps only: a teammate's
//! requests are refused, and none of these messages is ever theirs (`roles`).

use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::Arc;

use hive_protocol::{Control, HunkAsk, PastTurn, RestoreFrom};

use super::{Session, State};
use crate::hunks;
use crate::projects;
use crate::snapshot::Turn;
use crate::snapshot::restore::{Done, Failed, Place, Plan};

/// Why nothing is restored while an agent may be writing.
const WORKING: &str = "An agent works in this worktree: wait until its turn ends";
const OUTSIDE: &str = "Claude runs in this worktree without Hive following it, so Hive cannot \
                       tell whether it works: end it first";

impl State {
    /// Answers `list_turns` off the frame loop.
    pub(super) fn list_turns(self: &Arc<Self>, session: &Arc<Session>, path: String) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let titles = state.titles().await;
            let listed = tokio::task::block_in_place(|| {
                let dir = state.projects.worktree(&path)?;
                let turns = state.snapshots.history(&dir, &path)?;
                let at = Place {
                    dir: &dir,
                    id: &path,
                };
                Ok((turns, state.snapshots.saves(at)?))
            });
            let error = listed.as_ref().err().map(io::Error::to_string);
            let (turns, saves) = listed.unwrap_or_default();
            let reply = Control::Turns {
                path,
                turns: turns.into_iter().map(|t| past(t, &titles)).collect(),
                saves,
                error,
            };
            state.reply(&session, 0, &reply);
        });
    }

    /// Answers `plan_restore` off the frame loop.
    pub(super) fn plan_restore(
        self: &Arc<Self>,
        session: &Arc<Session>,
        path: String,
        (from, file): (RestoreFrom, Option<String>),
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let sessions = state.followed_sessions().await;
            let planned = tokio::task::block_in_place(|| {
                state.may_restore(&path, &sessions)?;
                let dir = state.projects.worktree(&path)?;
                let at = Place {
                    dir: &dir,
                    id: &path,
                };
                state.snapshots.plan(at, &from, file.as_deref())
            });
            let error = planned.as_ref().err().map(io::Error::to_string);
            let Plan {
                files, kept, token, ..
            } = planned.unwrap_or_default();
            let reply = Control::RestorePlan {
                path,
                from,
                file,
                files,
                kept,
                token,
                error,
            };
            state.reply(&session, 0, &reply);
        });
    }

    /// Answers `restore`, when `token` is that of its plan.
    pub(super) fn restore(
        self: &Arc<Self>,
        session: &Arc<Session>,
        path: String,
        (from, file): (RestoreFrom, Option<String>),
        token: String,
    ) {
        self.restoring(session, path, false, move |state, at, may| {
            let what = (&from, file.as_deref());
            let done = (state.snapshots).restore(at, what, &token, crate::hook::now_ms(), may);
            done.map(Some)
        });
    }

    /// Answers `undo_restore`.
    pub(super) fn undo_restore(self: &Arc<Self>, session: &Arc<Session>, path: String, save: u64) {
        self.restoring(session, path, true, move |state, at, may| {
            state.snapshots.undo(at, save, crate::hook::now_ms(), may)
        });
    }

    /// Answers `apply_hunk` for a discard (37.15): a restore of that one file.
    pub(super) fn discard_hunk(
        self: &Arc<Self>,
        session: &Arc<Session>,
        file: (String, String),
        ask: HunkAsk,
    ) {
        let (state, session, on) = (self.clone(), session.clone(), session.clone());
        on.spawn(async move {
            let path = file.0.clone();
            state.compared(&path).await;
            let _turn = state.changing.lock().await;
            let sessions = state.followed_sessions().await;
            let reply = tokio::task::block_in_place(|| {
                let of = (&state.projects, &*state.snapshots);
                let may = || state.may_restore(&path, &sessions);
                hunks::discard(of, file, &ask, crate::hook::now_ms(), &may)
            });
            if matches!(reply, Control::FileHunks { save: Some(_), .. }) {
                state.rewatch(Some(&path)).await;
            }
            state.reply(&session, 0, &reply);
        });
    }

    /// Waits until the files of the worktree `path` are no longer being compared, before
    /// `changing` is held: that may read a whole worktree, and the other worktrees' changes need
    /// not wait for it. What fails here fails again in what waits.
    async fn compared(&self, path: &str) {
        let sessions = self.followed_sessions().await;
        let _ = tokio::task::block_in_place(|| {
            self.may_restore(path, &sessions)?;
            let dir = self.projects.worktree(path)?;
            let at = Place {
                dir: &dir,
                id: path,
            };
            self.snapshots.compared(at)
        });
    }

    /// Runs `work` for the worktree `path` off the frame loop, in turn with what changes
    /// worktrees, and answers `restored`; its changes go out again. `work` asks its last
    /// argument right before it writes.
    fn restoring(
        self: &Arc<Self>,
        session: &Arc<Session>,
        path: String,
        undone: bool,
        work: impl FnOnce(&Self, Place, &dyn Fn() -> io::Result<()>) -> Result<Option<Done>, Failed>
        + Send
        + 'static,
    ) {
        let (state, session, on) = (self.clone(), session.clone(), session.clone());
        on.spawn(async move {
            state.compared(&path).await;
            let _turn = state.changing.lock().await;
            let sessions = state.followed_sessions().await;
            let done = tokio::task::block_in_place(|| {
                // Before the work too: the reason said is this one.
                state.may_restore(&path, &sessions)?;
                let dir = state.projects.worktree(&path)?;
                let at = Place {
                    dir: &dir,
                    id: &path,
                };
                work(&state, at, &|| state.may_restore(&path, &sessions))
            });
            let (files, save, error) = match done {
                Ok(Some(done)) => (done.files, Some(done.save), None),
                Ok(None) => (0, None, None),
                Err(failed) => (failed.files, failed.save, Some(failed.message)),
            };
            if save.is_some() {
                state.rewatch(Some(&path)).await;
            }
            let reply = Control::Restored {
                path,
                files,
                save,
                undone,
                error,
            };
            state.reply(&session, 0, &reply);
        });
    }

    /// The process sessions of the terminals whose agent Hive follows.
    async fn followed_sessions(&self) -> HashSet<i32> {
        let channels: HashSet<u32> = {
            let agents = self.agents.lock().await;
            agents.values().map(|agent| agent.channel).collect()
        };
        let terminals = self.terminals.lock().await;
        let followed = terminals.iter().filter(|(id, _)| channels.contains(id));
        followed.map(|(_, terminal)| terminal.session).collect()
    }

    /// Refuses while an agent, or a subagent, may be writing in the worktree `path`, or while a
    /// Claude that Hive does not follow (outside its terminals, not of `sessions`) runs there.
    /// Called off the async threads.
    fn may_restore(&self, path: &str, sessions: &HashSet<i32>) -> io::Result<()> {
        let works = |agent: &crate::states::Agent| agent.works_in(path);
        if self.agents.blocking_lock().values().any(works) {
            return Err(io::Error::other(WORKING));
        }
        let source = self.procs();
        let listed = self.projects.list();
        let here = |cwd: &std::path::Path| {
            projects::holder(&listed, cwd).is_some_and(|(_, w)| w.path == path)
        };
        let mut claudes = (crate::procs::list(source).into_iter())
            .filter(|p| p.comm == "claude" && !sessions.contains(&p.session));
        if claudes.any(|p| crate::procs::cwd(source, p.pid).is_some_and(|cwd| here(&cwd))) {
            return Err(io::Error::other(OUTSIDE));
        }
        Ok(())
    }
}

/// `turn` as the history lists it, named by its agent's title in `titles`, else by the start of
/// its session id.
fn past(turn: Turn, titles: &HashMap<String, String>) -> PastTurn {
    let title = titles.get(&turn.session).cloned();
    PastTurn {
        title: title.unwrap_or_else(|| turn.session.chars().take(8).collect()),
        session: turn.session,
        n: turn.n,
        prompt: turn.prompt,
        started_ms: turn.started_ms,
        late: turn.late,
        files: turn.files,
    }
}

#[cfg(unix)]
#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::{Duration, Instant};

    use hive_protocol::Frame;
    use serde_json::{Value, json};
    use tokio::sync::mpsc::UnboundedReceiver;

    use super::*;
    use crate::adapter::{Adapter, ClaudeCode};
    use crate::health::tests::{commit, run};
    use crate::states::Agent;

    /// The next message queued for an app, at most 10 s from now.
    async fn next(rx: &mut UnboundedReceiver<Frame>) -> Control {
        let frame = tokio::time::timeout(Duration::from_secs(10), rx.recv()).await;
        frame.unwrap().unwrap().to_control().unwrap()
    }

    struct Setup {
        state: Arc<State>,
        session: Arc<Session>,
        rx: UnboundedReceiver<Frame>,
        path: String,
        _dirs: (tempfile::TempDir, tempfile::TempDir),
    }

    impl Setup {
        fn new() -> Self {
            let (tmp, project) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            let state = super::super::test_state(tmp.path());
            run(project.path(), &["init", "-q"]);
            commit(project.path(), "a");
            let path = crate::paths::canonical(project.path()).unwrap();
            let path = path.display().to_string();
            state.projects.add(&path).unwrap();
            let (session, rx, _) = super::super::test_app(&state, None);
            Self {
                state,
                session,
                rx,
                path,
                _dirs: (tmp, project),
            }
        }

        /// Keeps a turn of `session` as the worktree is now.
        fn turn(&self, session: &str, prompt: Option<&str>) {
            let (dir, prompt) = (Path::new(&self.path), prompt.map(str::to_owned));
            let now = crate::hook::now_ms();
            let turns = &self.state.snapshots;
            (turns.take_prompted(dir, &self.path, session, now, prompt)).unwrap();
        }

        fn write(&self, name: &str, text: &str) {
            std::fs::write(Path::new(&self.path).join(name), text).unwrap();
        }

        /// The next message as the app reads it, which is of `kind`.
        async fn answer(&mut self, kind: &str) -> serde_json::Value {
            let message = serde_json::to_value(next(&mut self.rx).await).unwrap();
            assert_eq!(message["type"], kind, "{message}");
            message
        }

        /// The files a restore of all of it would change, its token and its error.
        async fn plan(&mut self, from: &RestoreFrom) -> (Value, String, Value) {
            let (path, what) = (self.path.clone(), (from.clone(), None));
            self.state.plan_restore(&self.session, path, what);
            let mut plan = self.answer("restore_plan").await;
            let token = plan["token"].as_str().unwrap().to_owned();
            (plan["files"].take(), token, plan["error"].take())
        }

        /// The end of a restore: how many files, its save, whether it was an undo, its error.
        async fn restored(&mut self) -> [Value; 4] {
            let mut end = self.answer("restored").await;
            ["files", "save", "undone", "error"].map(|key| end[key].take())
        }
    }

    fn from(session: &str) -> RestoreFrom {
        RestoreFrom::Turn {
            session: session.into(),
            n: None,
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_turn_is_listed_planned_restored_and_undone() {
        let mut s = Setup::new();
        s.turn("0123456789", Some("Fix it"));
        s.write("new.txt", "n");
        s.turn("named", None);
        let mut agent = Agent::new(1, Instant::now(), 0);
        agent.title = Some("tests".into());
        s.state.agents.lock().await.insert("named".into(), agent);
        s.state.list_turns(&s.session, s.path.clone());
        let listed = s.answer("turns").await;
        assert_eq!(listed["path"], s.path);
        assert_eq!(
            (&listed["saves"], &listed["error"]),
            (&json!([]), &json!(null))
        );
        let turns = listed["turns"].as_array().unwrap();
        let shown = |t: &Value| [t["title"].clone(), t["prompt"].clone(), t["n"].clone()];
        assert_eq!(
            turns.iter().map(shown).collect::<Vec<_>>(),
            [
                [json!("tests"), json!(null), json!(1)],
                [json!("01234567"), json!("Fix it"), json!(1)],
            ]
        );

        let from = from("0123456789");
        let (files, token, error) = s.plan(&from).await;
        let new = json!([{"path": "new.txt", "change": "delete"}]);
        assert_eq!((files, error), (new, json!(null)));
        // Another list than the one agreed to: nothing changes.
        let what = || (from.clone(), None);
        s.state
            .restore(&s.session, s.path.clone(), what(), "other".into());
        let [files, save, undone, error] = s.restored().await;
        assert_eq!([files, save, undone], [json!(0), json!(null), json!(false)]);
        assert!(error.as_str().unwrap().contains("changed since"));
        let new = Path::new(&s.path).join("new.txt");
        assert!(new.exists());
        s.state.restore(&s.session, s.path.clone(), what(), token);
        let [files, save, undone, error] = s.restored().await;
        assert_eq!(
            [files, undone, error],
            [json!(1), json!(false), json!(null)]
        );
        assert!(!new.exists());
        s.state
            .undo_restore(&s.session, s.path.clone(), save.as_u64().unwrap());
        let [files, again, undone, error] = s.restored().await;
        assert_eq!([files, undone, error], [json!(1), json!(true), json!(null)]);
        assert_ne!(again, save);
        assert_eq!(std::fs::read_to_string(new).unwrap(), "n");
        // Its answer lost, it is asked for again: it is done already.
        s.state
            .undo_restore(&s.session, s.path.clone(), save.as_u64().unwrap());
        let nothing = [json!(0), json!(null), json!(true), json!(null)];
        assert_eq!(s.restored().await, nothing);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn nothing_is_restored_while_an_agent_works_there_or_a_claude_hive_does_not_follow() {
        let mut s = Setup::new();
        s.turn("s", None);
        s.write("new.txt", "n");
        let (_, token, _) = s.plan(&from("s")).await;
        let refused = |undo: bool, why: &str| [json!(0), json!(null), json!(undo), json!(why)];
        let agents = [
            // At work here; a subagent of one elsewhere at work here.
            (Some(s.path.clone()), None),
            (Some("/elsewhere".to_owned()), Some(s.path.clone())),
        ];
        for (worktree, of_subagent) in agents {
            let mut agent = Agent::working(1, Instant::now());
            agent.worktree = worktree;
            if let Some(worktree) = of_subagent {
                let start = json!({"session_id": "w", "agent_id": "a", "cwd": worktree});
                let start = ClaudeCode.translate("SubagentStart", Some("1".into()), start);
                agent.apply("w", &start, 0, Instant::now(), &|cwd| Some(cwd.to_owned()));
            }
            s.state.agents.lock().await.insert("w".into(), agent);
            let what = (from("s"), None);
            s.state
                .restore(&s.session, s.path.clone(), what, token.clone());
            assert_eq!(s.restored().await, refused(false, WORKING));
            let (files, token, error) = s.plan(&from("s")).await;
            assert_eq!(
                (files, token.as_str(), error),
                (json!([]), "", json!(WORKING))
            );
        }
        // At work in another worktree only.
        let mut agent = Agent::working(1, Instant::now());
        agent.worktree = Some("/elsewhere".into());
        s.state.agents.lock().await.insert("w".into(), agent);
        assert_eq!(s.plan(&from("s")).await.2, json!(null));

        // A Claude in a terminal of the Mac's, or one of Hive's with no agent followed.
        let procs = s.state.procs_dir.clone().unwrap().join("77");
        std::fs::create_dir(&procs).unwrap();
        std::fs::write(procs.join("stat"), "77 (claude) S 1 77 77 0 0").unwrap();
        std::os::unix::fs::symlink(&s.path, procs.join("cwd")).unwrap();
        assert_eq!(s.plan(&from("s")).await.2, json!(OUTSIDE));
        s.state.undo_restore(&s.session, s.path.clone(), 1);
        assert_eq!(s.restored().await, refused(true, OUTSIDE));
        // The one of the agent followed, which its state speaks for.
        let terminal = crate::terminal::Terminal {
            session: 77,
            watch: crate::watch::Watch::default(),
            last_output: crate::terminal::LastOutput::new(),
            claude_dir: None,
        };
        s.state.terminals.lock().await.insert(1, terminal);
        assert_eq!(s.plan(&from("s")).await.2, json!(null));
    }

    /// A comparison may take minutes: another worktree can be made or removed meanwhile.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_restore_that_waits_for_a_comparison_keeps_no_other_worktree_waiting() {
        let mut s = Setup::new();
        s.turn("s", None);
        s.write("new.txt", "n");
        let (_, token, _) = s.plan(&from("s")).await;
        let (state, dir) = (s.state.clone(), Path::new(&s.path).to_owned());
        tokio::task::block_in_place(|| {
            state.snapshots.while_comparing(&dir, &s.path, |waited| {
                let what = (from("s"), None);
                state.restore(&s.session, s.path.clone(), what, token);
                let started = Instant::now();
                while !waited() && started.elapsed() < Duration::from_secs(10) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert!(waited() && state.changing.try_lock().is_ok());
                assert!(dir.join("new.txt").exists());
            });
        });
        assert_eq!(s.restored().await[0], json!(1));
        assert!(!dir.join("new.txt").exists());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_change_is_discarded_and_undone_but_not_while_an_agent_works_there() {
        use hive_protocol::HunkAction;
        let mut s = Setup::new();
        s.write("a.txt", "1\n2\n");
        run(Path::new(&s.path), &["add", "a.txt"]);
        s.write("a.txt", "one\n2\n");
        let file = || (s.path.clone(), "a.txt".to_owned());
        let listed = hunks::answer(&s.state.projects, file().0, file().1, None);
        let listed = serde_json::to_value(&listed).unwrap();
        // The new file, staged, and the change after it.
        assert_eq!(listed["hunks"].as_array().unwrap().len(), 2);
        let ask = HunkAsk {
            action: HunkAction::Discard,
            id: 1,
            version: listed["version"].as_str().map(str::to_owned),
            index: listed["index"].as_str().unwrap().to_owned(),
        };
        let mut agent = Agent::working(1, Instant::now());
        agent.worktree = Some(s.path.clone());
        s.state.agents.lock().await.insert("w".into(), agent);
        s.state.discard_hunk(&s.session, file(), ask.clone());
        let refused = s.answer("file_hunks").await;
        assert_eq!(
            [&refused["failed"], &refused["save"]],
            [&json!(WORKING), &json!(null)]
        );
        s.state.agents.lock().await.clear();
        let on_disk = Path::new(&s.path).join("a.txt");
        assert_eq!(std::fs::read_to_string(&on_disk).unwrap(), "one\n2\n");
        let file = (s.path.clone(), "a.txt".to_owned());
        s.state.discard_hunk(&s.session, file, ask);
        let done = s.answer("file_hunks").await;
        assert_eq!(done["failed"], json!(null));
        assert_eq!(std::fs::read_to_string(&on_disk).unwrap(), "1\n2\n");
        let save = done["save"].as_u64().unwrap();
        s.state.undo_restore(&s.session, s.path.clone(), save);
        assert_eq!(s.restored().await[3], json!(null));
        assert_eq!(std::fs::read_to_string(&on_disk).unwrap(), "one\n2\n");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_discard_that_waits_for_a_comparison_keeps_no_other_worktree_waiting() {
        use hive_protocol::HunkAction;
        let mut s = Setup::new();
        s.turn("s", None);
        s.write("a.txt", "1\n");
        run(Path::new(&s.path), &["add", "a.txt"]);
        s.write("a.txt", "one\n");
        let file = || (s.path.clone(), "a.txt".to_owned());
        let listed = hunks::answer(&s.state.projects, file().0, file().1, None);
        let listed = serde_json::to_value(&listed).unwrap();
        let ask = HunkAsk {
            action: HunkAction::Discard,
            id: 1,
            version: listed["version"].as_str().map(str::to_owned),
            index: listed["index"].as_str().unwrap().to_owned(),
        };
        let (state, dir) = (s.state.clone(), Path::new(&s.path).to_owned());
        let text = || std::fs::read_to_string(dir.join("a.txt")).unwrap();
        tokio::task::block_in_place(|| {
            state.snapshots.while_comparing(&dir, &s.path, |waited| {
                state.discard_hunk(&s.session, file(), ask);
                let started = Instant::now();
                while !waited() && started.elapsed() < Duration::from_secs(10) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert!(waited() && state.changing.try_lock().is_ok());
                assert_eq!(text(), "one\n");
            });
        });
        assert_eq!(s.answer("file_hunks").await["failed"], json!(null));
        assert_eq!(text(), "1\n");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_worktree_hive_does_not_follow_lists_and_restores_nothing() {
        let mut s = Setup::new();
        s.path = "/nope".into();
        s.state.list_turns(&s.session, s.path.clone());
        let listed = s.answer("turns").await;
        assert_eq!(listed["turns"], json!([]));
        let named = |error: &Value| error.as_str().unwrap().contains("/nope");
        assert!(named(&listed["error"]));
        assert!(named(&s.plan(&from("s")).await.2));
        s.state.undo_restore(&s.session, s.path.clone(), 1);
        assert!(named(&s.restored().await[3]));
    }
}

//! The tokens used by day, project and worktree (37.10), answered to the owner's apps only: one
//! task counts the logs ([`crate::usage_history`]) when an app asks and every [`EVERY`], since
//! Claude Code deletes its old logs whether or not anybody looked.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use hive_protocol::{Control, USAGE_DAYS, UsageCounting};
use tokio::sync::Notify;
use tokio::time::Instant;

use super::{Session, State};
use crate::usage_history::Pass;

/// How long after its start the service first counts the logs, unless an app asks before.
pub(super) const FIRST: Duration = Duration::from_secs(300);
/// How often it counts them again.
pub(super) const EVERY: Duration = Duration::from_secs(3600);
/// With nobody waiting, it rests this many times as long as it worked: a quarter of a core.
const REST: u32 = 3;
/// How long deleting or moving a session, or removing a worktree, waits at most for its logs to
/// be counted.
const FINISH: Duration = Duration::from_secs(5);

/// The apps waiting for a `usage_history`, each with the last one it asked.
#[derive(Default)]
pub(super) struct Asks {
    waiting: Mutex<Vec<Arc<Ask>>>,
    poke: Notify,
}

struct Ask {
    session: Arc<Session>,
    days: Vec<u64>,
    all_accounts: bool,
}

impl Asks {
    fn waiting(&self) -> MutexGuard<'_, Vec<Arc<Ask>>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `asks` wait no more; what was asked since does.
    fn answered(&self, asks: &[Arc<Ask>]) {
        let done = |ask: &Arc<Ask>| asks.iter().any(|done| Arc::ptr_eq(done, ask));
        self.waiting().retain(|ask| !done(ask));
    }
}

/// Whether `days` are some days, each after the one before, no more than a request may ask.
fn are_days(days: &[u64]) -> bool {
    (2..=USAGE_DAYS + 1).contains(&days.len()) && days.is_sorted_by(|a, b| a < b)
}

/// Counts the logs whenever an app asks, `first` from now, and then `every` so long.
pub(super) async fn drive(state: Arc<State>, first: Duration, every: Duration) {
    let mut due = Instant::now() + first;
    loop {
        tokio::select! {
            () = state.usage_asks.poke.notified() => {}
            () = tokio::time::sleep_until(due) => {}
        }
        state.count_usage().await;
        due = next_due(due, Instant::now(), every);
    }
}

/// When the logs are next counted with nobody asking: `due`, or `every` from `now` once it came.
fn next_due(due: Instant, now: Instant, every: Duration) -> Instant {
    if now < due { due } else { now + every }
}

/// How long the count rests after a pass that took `worked` with nobody waiting.
fn rest(worked: Duration) -> Duration {
    worked * REST
}

impl State {
    /// Keeps what `session` asked for the counting task, in place of what it asked before.
    pub(super) fn ask_usage(&self, session: &Arc<Session>, days: Vec<u64>, all_accounts: bool) {
        if !are_days(&days) {
            let message = format!("Usage is asked for 1 to {USAGE_DAYS} days in order");
            return self.reply(session, 0, &Control::Error { message });
        }
        let mut waiting = self.usage_asks.waiting();
        waiting.retain(|ask| ask.session.id != session.id);
        waiting.push(Arc::new(Ask {
            session: session.clone(),
            days,
            all_accounts,
        }));
        self.usage_asks.poke.notify_one();
    }

    /// Counts what the logs gained, answering the apps that wait after each pass; nothing once
    /// Hive is being uninstalled.
    async fn count_usage(&self) {
        let mut done = 0;
        while self.uninstalling().is_none() {
            let started = Instant::now();
            let pass = tokio::task::block_in_place(|| self.count_logs());
            done += pass.read;
            tokio::task::block_in_place(|| self.answer_usage(&pass, done));
            if pass.left == 0 {
                break;
            }
            let rest = match self.usage_asks.waiting().is_empty() {
                true => rest(started.elapsed()),
                false => Duration::ZERO,
            };
            // Stays stoppable even when it does not rest.
            tokio::task::yield_now().await;
            // One who asks meanwhile does not wait.
            let _ = tokio::time::timeout(rest, self.usage_asks.poke.notified()).await;
        }
    }

    fn count_logs(&self) -> Pass {
        let roots = self.accounts_sessions(None).roots();
        let projects = self.projects.list();
        self.usage_history
            .pass(&roots, &projects, crate::hook::now_ms())
    }

    /// Answers every app that waits; while logs are still to be counted, it waits on.
    fn answer_usage(&self, pass: &Pass, done: u64) {
        let open: HashSet<u64> = self.apps.all().iter().map(|s| s.id).collect();
        let asks = {
            let mut waiting = self.usage_asks.waiting();
            waiting.retain(|ask| open.contains(&ask.session.id));
            waiting.clone()
        };
        let counting = (pass.left > 0).then_some(UsageCounting {
            done,
            total: done + pass.left,
        });
        for ask in &asks {
            let answer = self.usage_answer(ask, counting.clone(), pass.error.clone());
            self.reply(&ask.session, 0, &answer);
        }
        if counting.is_none() {
            self.usage_asks.answered(&asks);
        }
    }

    fn usage_answer(
        &self,
        ask: &Ask,
        counting: Option<UsageCounting>,
        error: Option<String>,
    ) -> Control {
        let space = self.projects.current_env().claude_account;
        let dir = self.settings.known(space);
        let root = || -> PathBuf {
            let account = self.sessions.at(&[dir.as_deref()]).roots();
            account.into_iter().next().unwrap_or_default()
        };
        let root = (!ask.all_accounts).then(root);
        let projects = self.projects.list();
        let report = (self.usage_history).report(&projects, &ask.days, root.as_deref());
        Control::UsageHistory {
            days: report.days,
            all_accounts: ask.all_accounts,
            account: self.settings.account_name(dir.as_deref()),
            accounts: self.settings.account_dirs().len() as u32 + 1,
            projects: report.projects,
            since_ms: report.since_ms,
            missing_ms: report.missing_ms,
            counting,
            error,
        }
    }

    /// Counts what the log of a session still holds before `go` deletes it or moves it to
    /// another account (its folder says whose it is), for [`FINISH`] at most: whatever comes of
    /// it `go` goes on, and what could not be counted is said to be missing.
    pub(super) fn counted_first<T>(&self, log: &str, go: impl FnOnce() -> T) -> T {
        let (roots, projects) = (self.accounts_sessions(None).roots(), self.projects.list());
        let (now, deadline) = (crate::hook::now_ms(), std::time::Instant::now() + FINISH);
        let log = Path::new(log);
        let counted = (self.usage_history).finish(log, &roots, &projects, now, deadline);
        let went = go();
        if !counted && !log.exists() {
            self.usage_history.lose(now);
        }
        went
    }

    /// Counts what the logs of the worktree `path` hold before it is removed, for [`FINISH`] at
    /// most: the rest is counted after it.
    pub(super) fn leave_usage(&self, path: &str) {
        let (roots, projects) = (self.accounts_sessions(None).roots(), self.projects.list());
        let (now, deadline) = (crate::hook::now_ms(), std::time::Instant::now() + FINISH);
        (self.usage_history).leave(path, &roots, &projects, now, deadline);
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use std::path::Path;

    use hive_protocol::{Account, Frame, Settings};
    use serde_json::{Value, json};
    use tokio::sync::mpsc::UnboundedReceiver;

    use super::super::{test_app, test_state};
    use super::*;
    use crate::usage_history::{Limits, UsageHistory};

    /// Long enough that a test never sees the background count.
    const NEVER: Duration = Duration::from_secs(1000);

    const NULL: Value = Value::Null;

    /// How long each log is.
    const SIZE: u64 = 300;

    #[test]
    fn the_next_count_is_when_it_was_due_or_so_long_after_it() {
        let due = Instant::now() + NEVER;
        let second = Duration::from_secs(1);
        assert_eq!(next_due(due, due - second, NEVER), due);
        assert_eq!(next_due(due, due, NEVER), due + NEVER);
        assert_eq!(next_due(due, due + second, NEVER), due + second + NEVER);
        assert_eq!(rest(second), 3 * second);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn nothing_is_counted_before_it_is_due() {
        let tmp = tempfile::tempdir().unwrap();
        let (state, shop) = state(tmp.path());
        logged(&tmp.path().join("hive/claude-projects"), &shop, "a", 1);
        let task = tokio::spawn(drive(state, NEVER, NEVER));
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(!tmp.path().join("hive/usage-history.json").exists());
        task.abort();
    }

    /// A followed project's session log in the projects folder `root`, of one message of
    /// `input` tokens written now.
    fn logged(root: &Path, cwd: &str, id: &str, input: u64) {
        let dir = root.join(crate::sessions::normalized(cwd));
        std::fs::create_dir_all(&dir).unwrap();
        let message = json!({"id": id, "usage": {"input_tokens": input}});
        let line = json!({"type": "assistant", "timestamp": now(), "cwd": cwd,
            "message": message});
        // As long as every other: the rest is blanks.
        let line = format!("{:<1$}\n", line.to_string(), SIZE as usize - 1);
        assert_eq!(line.len() as u64, SIZE);
        std::fs::write(dir.join(format!("{id}.jsonl")), line).unwrap();
    }

    /// Now, as a log says it.
    fn now() -> String {
        let mut date = std::process::Command::new("date");
        let date = date.args(["-u", "+%Y-%m-%dT%H:%M:%S.000Z"]).output();
        let date = String::from_utf8(date.unwrap().stdout).unwrap();
        date.trim().to_owned()
    }

    /// The two days around now.
    fn days() -> Vec<u64> {
        let now = crate::hook::now_ms();
        vec![now - 86_400_000, now + 86_400_000]
    }

    async fn next(rx: &mut UnboundedReceiver<Frame>) -> Control {
        let frame = tokio::time::timeout(Duration::from_secs(10), rx.recv()).await;
        frame.unwrap().unwrap().to_control().unwrap()
    }

    /// The input tokens an answer says, whether it is of every account, the space's account,
    /// how many there are, and whether the count goes on.
    fn said(answer: Control) -> (u64, bool, String, u32, bool) {
        let answer = serde_json::to_value(answer).unwrap();
        assert_eq!(answer["type"], "usage_history");
        assert_eq!((&answer["error"], &answer["missing_ms"]), (&NULL, &NULL));
        assert!(answer["since_ms"].as_u64() > Some(0));
        let input = |rows: &Value| -> u64 {
            let rows = rows.as_array().unwrap().iter();
            rows.map(|row| row["tokens"]["input"].as_u64().unwrap())
                .sum()
        };
        assert_eq!(input(&answer["days"]), input(&answer["projects"]));
        let counting = &answer["counting"];
        if !counting.is_null() {
            let done = counting["done"].as_u64().unwrap();
            assert!(done > 0 && done < 3 * SIZE);
            assert_eq!(counting["total"], 3 * SIZE);
        }
        (
            input(&answer["days"]),
            answer["all_accounts"] == true,
            answer["account"].as_str().unwrap().to_owned(),
            answer["accounts"].as_u64().unwrap() as u32,
            !counting.is_null(),
        )
    }

    /// A state that reads one log a pass, its project, and its account `Work`.
    fn state(tmp: &Path) -> (Arc<State>, String) {
        let mut state = test_state(&tmp.join("hive"));
        let limits = Limits {
            pass: 1,
            ..Limits::default()
        };
        let file = tmp.join("hive/usage-history.json");
        Arc::get_mut(&mut state).unwrap().usage_history = UsageHistory::with_limits(file, limits);
        let shop = tmp.join("shop");
        std::fs::create_dir_all(&shop).unwrap();
        let shop = crate::paths::canonical(&shop).unwrap();
        let shop = shop.display().to_string();
        state.projects.add(&shop).unwrap();
        let mut settings = Settings::default();
        std::fs::create_dir_all(tmp.join("work")).unwrap();
        settings.claude.accounts.push(Account {
            name: "Work".into(),
            config_dir: tmp.join("work").display().to_string(),
            hive_folder: false,
        });
        state.settings.set(settings).unwrap();
        (state, shop)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_app_gets_what_is_counted_so_far_until_everything_is() {
        let tmp = tempfile::tempdir().unwrap();
        let (state, shop) = state(tmp.path());
        let default = tmp.path().join("hive/claude-projects");
        logged(&default, &shop, "a", 1);
        logged(&default, &shop, "b", 10);
        logged(&tmp.path().join("work/projects"), &shop, "c", 100);
        let (app, mut rx, _) = test_app(&state, None);
        let (gone, mut gone_rx, _) = test_app(&state, None);
        state.ask_usage(&gone, days(), true);
        state.apps.lock().retain(|s| s.id != gone.id);
        // Asked twice before the first answer: only the last one is answered.
        state.ask_usage(&app, days(), true);
        state.ask_usage(&app, days(), false);
        let task = tokio::spawn(drive(state.clone(), NEVER, NEVER));
        let mut answers = Vec::new();
        for _ in 0..3 {
            answers.push(said(next(&mut rx).await));
        }
        let ended: Vec<bool> = answers.iter().map(|a| a.4).collect();
        assert_eq!(ended, [true, true, false]);
        let default_name = state.settings.account_name(None);
        assert_eq!(answers[2], (11, false, default_name.clone(), 2, false));
        // Every account's, already counted.
        state.ask_usage(&app, days(), true);
        assert_eq!(
            said(next(&mut rx).await),
            (111, true, default_name, 2, false)
        );
        // The current space's account.
        let work = tmp.path().join("work").display().to_string();
        let as_work = |spaces: &mut crate::spaces::Spaces| {
            for space in &mut spaces.spaces {
                space.env.claude_account = Some(work.clone());
            }
            Ok(())
        };
        state.projects.change_spaces(as_work).unwrap();
        state.ask_usage(&app, days(), false);
        let of_work = (100, false, "Work".to_owned(), 2, false);
        assert_eq!(said(next(&mut rx).await), of_work);
        assert!(rx.try_recv().is_err());
        assert!(gone_rx.try_recv().is_err());
        // Forgotten right after its answer was sent, on another thread.
        crate::waiting::wait_for(|| state.usage_asks.waiting().is_empty()).await;
        task.abort();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn each_app_that_waits_is_answered_and_what_it_asks_meanwhile_is_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let (state, shop) = state(tmp.path());
        logged(&tmp.path().join("hive/claude-projects"), &shop, "a", 1);
        let (one, mut one_rx, _) = test_app(&state, None);
        let (two, mut two_rx, _) = test_app(&state, None);
        state.ask_usage(&one, days(), false);
        state.ask_usage(&two, days(), true);
        let counted = tokio::time::timeout(Duration::from_secs(10), state.count_usage()).await;
        assert_eq!(counted, Ok(()));
        assert!(!said(next(&mut one_rx).await).1);
        assert!(said(next(&mut two_rx).await).1);
        assert!(one_rx.try_recv().is_err() && two_rx.try_recv().is_err());
        // Another question of one's, before the answers to both are done.
        state.ask_usage(&one, days(), false);
        state.ask_usage(&two, days(), false);
        let asks = state.usage_asks.waiting().clone();
        state.ask_usage(&one, vec![1, 2], false);
        state.usage_asks.answered(&asks);
        let waiting: Vec<Vec<u64>> = {
            let waiting = state.usage_asks.waiting();
            waiting.iter().map(|ask| ask.days.clone()).collect()
        };
        assert_eq!(waiting, [[1, 2]]);
    }

    #[test]
    fn a_log_that_goes_before_it_could_be_counted_is_said_to_be_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let (state, shop) = state(tmp.path());
        let root = tmp.path().join("hive/claude-projects");
        let dir = root.join(crate::sessions::normalized(&shop));
        let missing = || {
            let report = (state.usage_history).report(&state.projects.list(), &days(), None);
            report.missing_ms.is_some()
        };
        let path = |id: &str| dir.join(format!("{id}.jsonl"));
        let go = |id: &str, to: &str| {
            let log = path(id);
            state.counted_first(&log.display().to_string(), || {
                std::fs::rename(&log, path(to)).unwrap();
            });
        };
        logged(&root, &shop, "a", 1);
        go("a", "b");
        assert!(!missing());
        // A file where its subagents' logs would be in: they cannot be looked for.
        std::fs::write(dir.join("b"), "").unwrap();
        // It did not go after all.
        go("b", "b");
        assert!(!missing());
        go("b", "c");
        assert!(missing());
    }

    #[tokio::test]
    async fn only_some_days_in_order_can_be_asked() {
        let tmp = tempfile::tempdir().unwrap();
        let state = test_state(tmp.path());
        let (app, mut rx, _) = test_app(&state, None);
        let most: Vec<u64> = (0..=90).collect();
        for days in [vec![], vec![1], vec![1, 1], vec![2, 1], (0..=91).collect()] {
            state.ask_usage(&app, days, false);
            let message = "Usage is asked for 1 to 90 days in order".into();
            assert_eq!(next(&mut rx).await, Control::Error { message });
            assert!(state.usage_asks.waiting().is_empty());
        }
        for days in [vec![1, 2], most] {
            state.ask_usage(&app, days.clone(), false);
            assert_eq!(state.usage_asks.waiting()[0].days, days);
            assert_eq!(state.usage_asks.waiting().len(), 1);
        }
        assert!(rx.try_recv().is_err());
    }

    /// Whether `ready` within 10 s.
    async fn within(mut ready: impl FnMut() -> bool) -> bool {
        let poll = async {
            while !ready() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let wait = tokio::time::timeout(Duration::from_secs(10), poll);
        wait.await.is_ok()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_logs_are_counted_now_and_then_with_nobody_asking_but_not_while_uninstalling() {
        let tmp = tempfile::tempdir().unwrap();
        let (state, shop) = state(tmp.path());
        let root = tmp.path().join("hive/claude-projects");
        logged(&root, &shop, "a", 1);
        logged(&root, &shop, "b", 1);
        let file = tmp.path().join("hive/usage-history.json");
        let has = |name: &str| {
            let kept = std::fs::read_to_string(&file).unwrap_or_default();
            kept.contains(name)
        };
        let every = Duration::from_millis(20);
        let task = tokio::spawn(drive(state.clone(), every, every));
        // Every log in the one count, and again later.
        assert!(within(|| has("a.jsonl") && has("b.jsonl")).await);
        logged(&root, &shop, "c", 1);
        assert!(within(|| has("c.jsonl")).await);
        task.abort();
        *state.uninstalling() = Some(Default::default());
        std::fs::remove_file(&file).unwrap();
        state.count_usage().await;
        assert!(!file.exists());
    }
}

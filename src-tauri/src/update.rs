//! Updates (4.19, 19.11, 33.17, `docs/spike/smooth-update.md` §6). A running Hive looks for a
//! newer release when the page connects, every [`CHECK_EVERY`] after, when the computer wakes
//! past that, and from the menu; one check at a time. A newer release downloads at once, its
//! progress in the title bar (`update_downloading`), and waits saved in the cache folder
//! (`download`) for the click (`update_ready`). The click installs it now, or once no local agent
//! is in the middle of a turn and no open file has unsaved edits (`update_waiting`, then a
//! countdown of [`COUNTDOWN`] seconds); then Hive restarts, without taking the focus when another
//! app is in front ([`BACKGROUND`]).

use std::ffi::OsString;
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use hive_protocol::plugin::list::ListRead;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_updater::{Update, Updater};

use crate::{download, Hive, Link, TRANSLOCATED};

/// How often a running Hive looks for a newer release (33.17, changes #29: "ao abrir" becomes
/// "ao abrir e enquanto roda"). A constant, not a setting.
pub const CHECK_EVERY: Duration = Duration::from_secs(30 * 60);
/// The seconds an unattended restart counts down, with "Not now", before it goes (33.17).
pub const COUNTDOWN: u8 = 10;
/// One second of the countdown; shorter in tests.
pub const TICK: Duration = Duration::from_secs(1);
/// The argument of a Hive relaunched by an update while another app was in front: it starts
/// without activating itself (`main.rs`, [`background_launch`]).
pub const BACKGROUND: &str = "--background";
/// What relaunches the app without taking the focus (macOS's `open -n -g`).
pub const OPEN: &str = "/usr/bin/open";
/// The most characters of a release's version the UI is shown: it comes from `latest.json`,
/// whose text no signature covers.
pub const VERSION_SHOWN: usize = 32;

/// The update checks: whether one runs (and whether the menu asked for it, or joined it), and
/// when the last one started.
#[derive(Default)]
pub struct Checks {
    pub(crate) running: Option<bool>,
    pub(crate) last: Option<SystemTime>,
}

/// What the title bar's update slot shows, kept on the local link: the last state sent, shown
/// again to a page that looks once more (a reload, the menu), and the wait for the agents.
#[derive(Default)]
pub struct Slot {
    /// The last `update_downloading`, `update_ready` or `update_waiting` sent.
    pub(crate) shown: Option<Value>,
    /// The wait running (`install_update {when_idle}`), by its number.
    pub(crate) waiting: Option<u64>,
    /// The last wait's number.
    pub(crate) waits: u64,
}

/// `version` as the UI shows it: at most [`VERSION_SHOWN`] characters.
pub fn shown_version(version: &str) -> String {
    version.chars().take(VERSION_SHOWN).collect()
}

/// A download's progress in whole percent, `None` without a length to measure it against.
pub fn percent(done: u64, total: Option<u64>) -> Option<u8> {
    let total = total.filter(|total| *total > 0)?;
    let part = u128::from(done.min(total)) * 100 / u128::from(total);
    Some(u8::try_from(part).unwrap_or(100))
}

/// Whether the app's arguments say an update relaunched it in the background ([`BACKGROUND`]).
pub fn background_launch(args: impl IntoIterator<Item = OsString>) -> bool {
    args.into_iter().skip(1).any(|arg| arg == BACKGROUND)
}

/// What the app's log says of an update check that offered nothing: why it failed, or nothing
/// when no newer version was found (32.8q2). The check at start shows no notice, so a failure
/// is only ever seen here.
pub fn check_note(error: Option<&str>) -> String {
    error.map_or_else(String::new, |error| {
        format!("hive-app: update check failed: {error}\n")
    })
}

/// What the app's log says of a relaunch ([`Hive::relaunch`]) that failed; nothing when it ran.
pub fn relaunch_note(ran: std::io::Result<std::process::Output>) -> Option<String> {
    match ran {
        Ok(output) if output.status.success() => None,
        Ok(output) => Some(format!(
            "hive-app: cannot relaunch the updated app ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )),
        Err(error) => Some(format!(
            "hive-app: cannot relaunch the updated app: {error}"
        )),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Link {
    /// Shows `message` in the update slot and keeps it to show again.
    fn show_update(&mut self, message: Value) {
        self.to_ui(message.clone());
        self.slot.shown = Some(message);
    }

    /// The slot back to the downloaded update's button, or empty without one.
    fn show_saved(&mut self) {
        match self
            .update
            .as_ref()
            .map(|(update, _)| ready(&update.version))
        {
            Some(message) => self.show_update(message),
            None => {
                self.slot.shown = None;
                self.to_ui(json!({"type": "update_cleared"}));
            }
        }
    }

    /// A download that ended without a new update (failed, or not kept): the slot that showed
    /// it goes back.
    fn download_ended(&mut self) {
        let downloading = self.slot.shown.as_ref();
        if downloading.is_some_and(|shown| shown["type"] == "update_downloading") {
            self.show_saved();
        }
    }

    /// What holds the wait `id` while it goes on (the local agents in the middle of a turn, the
    /// open files with unsaved edits, 33.18), with the update's version as shown; `None` once it
    /// ended: "Not now", "Update now", a newer wait, or the update gone.
    fn wait_state(&self, id: u64) -> Option<(Holding, String)> {
        let (update, _) = self
            .update
            .as_ref()
            .filter(|_| self.slot.waiting == Some(id))?;
        let holding = Holding {
            agents: self.mid_turn.len(),
            unsaved: self.unsaved,
        };
        Some((holding, shown_version(&update.version)))
    }

    /// Shows the wait for `version`: for what holds it to end, or `seconds` before the restart
    /// (0: now).
    fn show_waiting(&mut self, version: &str, holding: Holding, seconds: Option<u8>) {
        let message = json!({
            "type": "update_waiting",
            "version": version,
            "agents": holding.agents,
            "unsaved": holding.unsaved,
            "seconds": seconds,
        });
        self.show_update(message);
    }

    /// Shows the slot's state again (a page that looks once more, a check the menu joined).
    fn show_again(&self) {
        if let Some(shown) = &self.slot.shown {
            self.to_ui(shown.clone());
        }
    }

    /// Hive is uninstalled (23.5): no update is installed on quitting, nor by a wait for the
    /// agents, and the slot empties.
    pub(crate) fn drop_update(&mut self) {
        self.update = None;
        self.slot.waiting = None;
        self.changed.send_replace(());
        if self.slot.shown.take().is_some() {
            self.to_ui(json!({"type": "update_cleared"}));
        }
    }

    /// Ends the wait for the agents, if any; true when there was one.
    fn stop_waiting(&mut self) -> bool {
        let stopped = self.slot.waiting.take().is_some();
        self.changed.send_replace(());
        stopped
    }
}

/// What an update waiting to restart waits for (33.17, 33.18): the local agents in the middle of
/// a turn, and the open files with unsaved edits, which the restart would lose.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Holding {
    agents: usize,
    unsaved: usize,
}

impl Holding {
    /// Nothing holds the restart: its countdown may run.
    fn free(self) -> bool {
        self == Self::default()
    }
}

/// A download's bytes so far and the whole percent shown last (none at first, as
/// `update_downloading` starts).
#[derive(Default)]
pub(crate) struct Progress {
    done: u64,
    shown: Option<u8>,
}

impl Progress {
    /// Adds a `chunk` of bytes out of `total`; the percent to show when it changed.
    pub(crate) fn step(&mut self, chunk: usize, total: Option<u64>) -> Option<Option<u8>> {
        self.done = self
            .done
            .saturating_add(u64::try_from(chunk).unwrap_or(u64::MAX));
        let now = percent(self.done, total);
        (now != self.shown).then(|| {
            self.shown = now;
            now
        })
    }
}

/// `update_ready` for `version`.
fn ready(version: &str) -> Value {
    json!({"type": "update_ready", "version": shown_version(version)})
}

impl Hive {
    /// Asks the release endpoint for a newer version (4.19) and downloads it at once, its
    /// progress shown. No newer version, or a failed check (offline, GitHub down), says nothing
    /// but in the app's log, unless the menu asked (`manual`, 17.13): that check answers
    /// `update_checked`. A check while another runs does not start: a `manual` one makes the
    /// running one answer. A version already downloaded shows again and is not fetched again;
    /// a newer one replaces it; while an update waits for the agents nothing new is fetched.
    pub async fn check_update(&self, updater: tauri_plugin_updater::Result<Updater>, manual: bool) {
        if !self.begin_check(manual) {
            return;
        }
        self.look(updater, manual).await;
        lock(&self.checks).running = None;
    }

    /// Starts a check, unless one runs: then a `manual` one joins it. True when it started.
    pub(crate) fn begin_check(&self, manual: bool) -> bool {
        let mut checks = lock(&self.checks);
        if let Some(running) = &mut checks.running {
            *running |= manual;
            return false;
        }
        checks.running = Some(manual);
        checks.last = Some(SystemTime::now());
        true
    }

    /// Whether the running check answers what it found: the menu asked for it, or joined it.
    pub(crate) fn asked(&self) -> bool {
        lock(&self.checks).running == Some(true)
    }

    /// Shows the update slot's state again to the page that asks (`check_update`: a page that
    /// connects or reloads, the menu), also while a check runs.
    pub fn show_update_again(&self) {
        self.link().show_again();
    }

    /// A check that found nothing new answers the menu (`manual`) with the slot as it is.
    fn answer(&self, manual: bool) {
        if manual {
            self.link().show_again();
        }
    }

    /// Ends [`Hive::check_regularly`]: the app ends (`RunEvent::Exit`).
    pub fn end_checks(&self) {
        self.ending.notify_one();
    }

    async fn look(&self, updater: tauri_plugin_updater::Result<Updater>, manual: bool) {
        let (saved, waiting) = {
            let link = self.link();
            let saved = link
                .update
                .as_ref()
                .map(|(update, _)| update.version.clone());
            (saved, link.slot.waiting.is_some())
        };
        if waiting || (manual && saved.is_some()) {
            return;
        }
        let update = match async { updater?.check().await }.await {
            Ok(Some(update)) => update,
            checked => return self.checked(self.asked(), checked.err().map(|e| e.to_string())),
        };
        if saved.as_deref() == Some(update.version.as_str()) {
            return self.answer(self.asked());
        }
        eprintln!("hive-app: update {} found, downloading", update.version);
        let version = shown_version(&update.version);
        let downloading = |percent: Option<u8>| json!({"type": "update_downloading", "version": version, "percent": percent});
        {
            let mut link = self.link();
            // An update began waiting for the agents while this one was looked for: the wait
            // goes on with the one it has, the next check after the restart finds this one.
            if link.slot.waiting.is_some() {
                drop(link);
                return self.answer(self.asked());
            }
            link.show_update(downloading(None));
        }
        let mut progress = Progress::default();
        let on_chunk = |chunk: usize, total: Option<u64>| {
            let changed = progress.step(chunk, total);
            let mut link = self.link();
            // Not shown once an update waits for the agents: the slot shows the wait.
            let changed = changed.filter(|_| link.slot.waiting.is_none());
            changed
                .into_iter()
                .for_each(|now| link.show_update(downloading(now)));
        };
        let bytes = update.download(on_chunk, || {}).await;
        let bytes = bytes.map_err(|error| error.to_string());
        self.downloaded(update, bytes, self.asked()).await;
    }

    /// A check that found nothing to offer: `update_checked {error}` (null: up to date) when the
    /// user asked for it (`manual`); nothing for the others, which the next check repeats.
    fn checked(&self, manual: bool, error: Option<String>) {
        // Said in the app's log whoever asked: the check at start shows no notice (32.8q2).
        eprint!("{}", check_note(error.as_deref()));
        if manual {
            self.link()
                .to_ui(json!({"type": "update_checked", "error": error}));
        }
    }

    /// A downloaded update, its signature checked, is saved to wait for `install_update` or the
    /// app's exit, and goes to the UI as `update_ready {version}`. A failed download or save is
    /// answered as a failed check, and the slot goes back to what it showed before.
    pub(crate) async fn downloaded(
        &self,
        update: Update,
        bytes: Result<Vec<u8>, String>,
        manual: bool,
    ) {
        let to_save = bytes.and_then(|bytes| match self.update_dir.clone() {
            Some(dir) => Ok((bytes, dir)),
            None => Err("cannot save the update: no cache folder".to_owned()),
        });
        let before = {
            let mut link = self.link();
            // An update waits for the agents (it began during the download): it is the one
            // installed, this one is not kept. Looked at, and the saved one taken, under one
            // lock: a wait cannot begin in between and lose the update it waits with.
            if link.slot.waiting.is_some() {
                drop(link);
                eprintln!(
                    "hive-app: update {} not kept: another one waits for the agents",
                    update.version
                );
                return self.answer(manual);
            }
            match &to_save {
                // The one saved before goes first: it is the same file.
                Ok(_) => link.update.take(),
                Err(_) => {
                    link.download_ended();
                    None
                }
            }
        };
        // Its file removed outside the lock.
        drop(before);
        let (bytes, dir) = match to_save {
            Ok(to_save) => to_save,
            Err(error) => return self.checked(manual, Some(error)),
        };
        // Written, and hashed, on a thread of its own, off the runtime that runs every link
        // (R32.3.7).
        // A save that panicked (its thread's message already printed) is a save that failed.
        let save = tokio::task::spawn_blocking(move || download::save(&dir, &bytes));
        let stopped = Err("cannot save the update: it stopped".to_owned());
        let saved = match save.await.unwrap_or(stopped) {
            Ok(saved) => saved,
            Err(error) => {
                self.link().download_ended();
                return self.checked(manual, Some(error));
            }
        };
        eprintln!(
            "hive-app: update {} downloaded, ready to install",
            update.version
        );
        let mut link = self.link();
        link.show_update(ready(&update.version));
        link.update = Some((update, saved));
    }

    /// Installs the downloaded update now, or (`when_idle`) once no local agent is in the
    /// middle of a turn: working, with subagents, or waiting for a permission, a plan or an
    /// answer (an agent waiting for the next message does not hold it), and no open file has
    /// unsaved edits (33.18: the restart would lose them), after a countdown of [`COUNTDOWN`]
    /// seconds. Then Hive restarts.
    pub async fn install_update(&self, when_idle: bool) {
        if when_idle {
            return self.install_when_idle().await;
        }
        self.link().stop_waiting();
        self.install_now().await;
    }

    /// Runs the installer of the downloaded update, then restarts. On Windows the installer
    /// ends the app itself.
    async fn install_now(&self) {
        let pending = self.pending();
        let pending = pending.unwrap_or_else(|| Err("no update to install".to_owned()));
        let result = match pending {
            // Read back, checked and installed on a thread of its own, off the runtime that
            // runs every link (R32.3.7); one that panicked failed.
            Ok(install) => {
                let stopped = Err("the update's installer stopped".to_owned());
                tokio::task::spawn_blocking(install)
                    .await
                    .unwrap_or(stopped)
            }
            Err(error) => Err(error),
        };
        self.installed(result).await;
    }

    /// Waits for the local agents mid-turn and the unsaved edits, counts down, then installs;
    /// until the wait ends ("Not now", "Update now", the update gone).
    async fn install_when_idle(&self) {
        let (id, mut changed) = {
            let mut link = self.link();
            if link.update.is_none() {
                let error = json!({"type": "update_failed", "error": "no update to install"});
                link.to_ui(error);
                return;
            }
            link.slot.waits += 1;
            link.slot.waiting = Some(link.slot.waits);
            // An older wait sees it is over and ends.
            link.changed.send_replace(());
            (link.slot.waits, link.changed.subscribe())
        };
        let mut shown = None;
        loop {
            let Some((holding, version)) = self.link().wait_state(id) else {
                return;
            };
            if holding.free() {
                if self.count_down(id).await {
                    break;
                }
                // Cut short: by a change, which `changed` has seen too.
                shown = None;
            } else if shown != Some(holding) {
                self.link().show_waiting(&version, holding, None);
                shown = Some(holding);
            }
            // The sender lives in the link, as long as `self`: this ends at a change.
            changed.changed().await.ok();
        }
        self.install_now().await;
    }

    /// Counts [`COUNTDOWN`] seconds down. True when it ended with the wait still on and nothing
    /// holding it: the wait is over, the restart goes. False when an agent started a turn, a
    /// file got unsaved edits, or the wait ended.
    async fn count_down(&self, id: u64) -> bool {
        for seconds in (1..=COUNTDOWN).rev() {
            if !self.show_countdown(id, seconds) {
                return false;
            }
            tokio::time::sleep(self.tick).await;
        }
        let mut link = self.link();
        let Some((holding, version)) = link.wait_state(id).filter(|(h, _)| h.free()) else {
            return false;
        };
        link.slot.waiting = None;
        link.show_waiting(&version, holding, Some(0));
        true
    }

    /// Shows `seconds` left before the wait `id` restarts the app; false, showing nothing, once
    /// the wait ended, an agent started a turn or a file got unsaved edits.
    fn show_countdown(&self, id: u64, seconds: u8) -> bool {
        let mut link = self.link();
        let Some((holding, version)) = link.wait_state(id).filter(|(h, _)| h.free()) else {
            return false;
        };
        link.show_waiting(&version, holding, Some(seconds));
        true
    }

    /// How many open files have unsaved edits, as the page says when it changes (33.18):
    /// quitting asks while any has, and an update that waits restarts only once none has.
    pub fn unsaved_edits(&self, count: u32) {
        let mut link = self.link();
        link.unsaved = usize::try_from(count).unwrap_or(usize::MAX);
        link.changed.send_replace(());
    }

    /// "Not now" or "Don't update yet" (33.17): the wait for the agents ends, and the slot
    /// offers the update again.
    pub fn cancel_update(&self) {
        let mut link = self.link();
        if link.stop_waiting() {
            link.show_saved();
        }
    }

    /// Installs the downloaded update, if any, so the next start runs it ([`Hive::pending`]).
    pub fn install_pending(&self) -> Option<Result<(), String>> {
        Some(self.pending()?.and_then(|install| install()))
    }

    /// The downloaded update's install, to run, if any. Taken once: the exit that follows
    /// `install_update`'s restart does not install it again. A translocated app cannot replace
    /// itself, so it says why instead of running the installer (17.10). Its saved installer is
    /// removed either way.
    fn pending(&self) -> Option<Result<crate::Install, String>> {
        let (update, saved) = self.link().update.take()?;
        if self.translocated {
            return Some(Err(TRANSLOCATED.to_owned()));
        }
        let install = std::sync::Arc::clone(self.install.as_ref()?);
        let dir = self.update_dir.clone();
        Some(Ok(Box::new(move || {
            let bytes = saved.read()?;
            // The next start says it updated (`update_installed`), if it runs this version.
            dir.iter()
                .for_each(|dir| download::mark(dir, &update.version));
            install(&update, &bytes)
        })))
    }

    /// Restarts once installed; a failure goes to the UI as `update_failed {error}`.
    pub(crate) async fn installed(&self, result: Result<(), String>) {
        match result {
            Ok(()) => self.restart().await,
            Err(error) => {
                let mut link = self.link();
                link.slot.shown = None;
                link.to_ui(json!({"type": "update_failed", "error": error}));
            }
        }
    }

    /// Restarts the app on the installed update: as Tauri does (the new one comes to the
    /// front), or, when another app is in front and the app has its bundle, by ending it and
    /// relaunching it in the background once it ended ([`Hive::relaunch`]).
    async fn restart(&self) {
        // Asking the windows waits for the main thread: not on a worker of the runtime.
        let front = self.front.clone();
        let front = tokio::task::spawn_blocking(move || front.is_none_or(|front| front()));
        let front = front.await.unwrap_or(true);
        match &self.exit {
            Some(exit) if !front && self.app_bundle.is_some() => {
                self.relaunching.store(true, SeqCst);
                exit();
            }
            _ => self.restart.iter().for_each(|restart| restart()),
        }
    }

    /// Whether the app ends to be relaunched in the background ([`Hive::restart`]).
    pub fn relaunching(&self) -> bool {
        self.relaunching.load(SeqCst)
    }

    /// Opens the app's bundle again without taking the focus (`open -n -g <bundle> --args
    /// --background`), once the ending app let go of its single instance. A failure is said in
    /// the app's log, and returned: the update is installed, the next launch runs it.
    pub fn relaunch(&self) -> Option<String> {
        let bundle = self.app_bundle.as_ref()?;
        let (program, args) = &self.relaunch;
        let mut open = Command::new(program);
        open.args(args)
            .arg(bundle)
            .args(["--args", BACKGROUND])
            .stdin(Stdio::null());
        let note = relaunch_note(open.output());
        if let Some(note) = &note {
            eprintln!("{note}");
        }
        note
    }

    /// Looks for an update every [`CHECK_EVERY`] (`check_every`), and when the computer wakes
    /// ([`Hive::woke`]) if that long passed since the last check: a sleeping computer's clock
    /// does not move this timer on. Runs until the app ends ([`Hive::end_checks`]).
    pub async fn check_regularly<F>(&self, updater: F)
    where
        F: Fn() -> tauri_plugin_updater::Result<Updater>,
    {
        let mut next = tokio::time::Instant::now() + self.check_every;
        let greeted = self.link().greeted.clone();
        loop {
            tokio::select! {
                () = self.ending.notified() => return,
                () = tokio::time::sleep_until(next) => {}
                () = self.woken.notified() => if !self.due() {
                    continue;
                },
                // Hive may be open for less than that each day.
                () = greeted.notified() => {
                    self.look_at_list();
                    continue;
                }
            }
            self.check_update(updater(), false).await;
            self.look_at_list();
            next = tokio::time::Instant::now() + self.check_every;
        }
    }

    /// Hive's list of plugins too (39.12f): the service reads it if a day went by. Without one the
    /// next check asks, and the next connection.
    fn look_at_list(&self) {
        let _ = self.read_plugin_list(ListRead::Daily);
    }

    /// Whether [`CHECK_EVERY`] passed since the last check started, by the wall clock (one set
    /// back is not due).
    fn due(&self) -> bool {
        let last = lock(&self.checks).last;
        last.is_none_or(|last| last.elapsed().is_ok_and(|ago| ago >= self.check_every))
    }
}

/// Looks for updates while the app runs ([`Hive::check_regularly`]), on Tauri's runtime; the
/// task ends with the app.
pub fn check_regularly<R: Runtime>(app: AppHandle<R>) -> tauri::async_runtime::JoinHandle<()> {
    tauri::async_runtime::spawn(async move {
        use tauri_plugin_updater::UpdaterExt;
        app.state::<Hive>().check_regularly(|| app.updater()).await;
    })
}

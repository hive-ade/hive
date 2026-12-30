//! The user's settings, owned by the service (#37) and kept in
//! `~/.hive/settings.json`. The app reads and saves them whole through the
//! protocol (`get_settings`, `set_settings`); ranges are checked here.

use std::ffi::OsStr;
use std::fs::DirBuilder;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use hive_protocol::{
    Account, AccountDir, AccountInstructions, ClaudeSettings, Control, DEFAULT_ACCOUNT, GhSettings,
    HOST_LIMIT, InstructionsState, ProjectScripts, ProjectSettings, RemoteSettings, Settings,
    check_host, check_login, keymap,
};

use crate::code::change::{self, Answers};
use crate::git::read_limited;
use crate::instructions;
use crate::rules::{self, Rule};
use crate::spaces;
use crate::theme;
use crate::wrapper::write_atomic;

/// Largest settings file read or written.
const FILE_LIMIT: u64 = 256 * 1024;
/// Longest font family, branch or script name kept.
const TEXT_LIMIT: usize = 256;
/// Longest script kept.
const SCRIPT_LIMIT: usize = 16 * 1024;
/// Most Claude accounts kept: checked first, since the other account checks are pairwise.
const ACCOUNT_LIMIT: usize = 64;

pub struct Store {
    file: PathBuf,
    /// The settings in use, and why the file was ignored (until the settings are saved).
    current: Mutex<(Settings, Option<String>)>,
    /// Where Hive makes the Claude account folders (22.3, [`crate::paths::Paths::accounts_dir`]);
    /// empty until [`Store::with_accounts`].
    accounts: PathBuf,
    /// The file's `claude.account`, the account selected before 22.5, until the spaces have it
    /// ([`Store::migrate_account`]): `Some(None)` for the default account or a folder no
    /// account has.
    selected: Mutex<Option<Option<String>>>,
    /// The `<plugin>.<id>` commands of the plugins in use (31.2d), which the keymap may bind:
    /// none until the plugins are read ([`Store::set_plugin_commands`]).
    plugin_commands: Mutex<Vec<String>>,
    /// The folders of the accounts removed whose folder is still being deleted (32.8n): set
    /// aside ([`Store::set_aside`]), so their names are free, but never an account's again
    /// until the delete ends. Each with where it was set aside, a name of its own.
    deleting: Mutex<Vec<(PathBuf, PathBuf)>>,
    /// The user's home folder, whose `.claude` is no account's own to make a `CLAUDE.md` in
    /// (33.22); none until [`Store::with_home`].
    home: Option<PathBuf>,
}

/// The folders set aside so far, so each has a name of its own.
static ASIDE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl Store {
    /// Loads `file`. A missing file is the defaults; an unreadable or invalid one is the
    /// defaults too, with a warning for the app, and stays untouched until the user saves.
    pub fn load(file: PathBuf) -> Self {
        Self::open(file, false)
    }

    /// Loads `file` as [`Store::load`] does, except that a missing file is a new install's
    /// settings ([`new_install`]) when `fresh`: Hive has never run here
    /// ([`crate::paths::Paths::used`]; [`first_start`] wrote them, or could not). An install
    /// that has run but never saved its settings keeps the defaults, One Dark and One Light
    /// (33.20, Q8).
    pub fn open(file: PathBuf, fresh: bool) -> Self {
        let (current, selected) = match read(&file) {
            Ok((settings, selected)) => ((settings, None), selected),
            Err(err) if err.kind() == io::ErrorKind::NotFound && fresh => {
                ((new_install(), None), None)
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                ((Settings::default(), None), None)
            }
            Err(err) => {
                let warning = format!(
                    "Ignoring {}: {err}. Using the defaults until the settings are saved.",
                    file.display()
                );
                eprintln!("hive: warning: {warning}");
                ((Settings::default(), Some(warning)), None)
            }
        };
        Self {
            file,
            current: Mutex::new(current),
            accounts: PathBuf::new(),
            selected: Mutex::new(selected),
            plugin_commands: Mutex::default(),
            deleting: Mutex::default(),
            home: None,
        }
    }

    /// Hands the account selected before 22.5 (when it is one of the accounts) to `give`, which
    /// makes it every space's, then saves the settings without it, so nothing changes on
    /// upgrade. Nothing is saved when `give` fails (the warning is logged): the next start
    /// tries again.
    pub fn migrate_account(&self, give: &mut dyn FnMut(&str) -> Result<(), String>) {
        let mut selected = self.selected.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(dir) = selected.as_ref() else {
            return;
        };
        let mut current = self.current();
        let settings = current.0.clone();
        let saved = (dir.as_deref().map_or(Ok(()), give))
            .and_then(|()| self.save_in(&mut current, settings).map(drop));
        match saved {
            Ok(()) => *selected = None,
            Err(err) => eprintln!(
                "hive: warning: the selected Claude account is not the spaces' yet: {err}"
            ),
        }
    }

    /// The store, making the Claude account folders in `accounts` (22.3).
    pub fn with_accounts(mut self, accounts: PathBuf) -> Self {
        mark(&mut self.current().0, &accounts);
        self.accounts = accounts;
        self
    }

    /// The store, with the user's home folder `home` (33.22).
    pub fn with_home(mut self, home: Option<PathBuf>) -> Self {
        self.home = home;
        self
    }

    /// Makes each account's `CLAUDE.md` import the user's `~/.claude/CLAUDE.md` where it has
    /// none (33.22), while `claude.share_instructions` is on; at the service's start.
    pub fn ensure_instructions(&self) {
        let current = self.current();
        let claude = &current.0.claude;
        if claude.share_instructions {
            let dirs = claude.accounts.iter().map(|a| a.config_dir.as_str());
            self.ensure_in(dirs);
        }
    }

    /// [`instructions::ensure`] for each of `dirs`, a failure logged (never stopping anything).
    fn ensure_in<'a>(&self, dirs: impl Iterator<Item = &'a str>) {
        for dir in dirs {
            if let Err(err) = instructions::ensure(Path::new(dir), self.home.as_deref()) {
                eprintln!(
                    "hive: warning: cannot make {}: {err}",
                    Path::new(dir).join(instructions::FILE).display()
                );
            }
        }
    }

    /// Whether each account reads the user's `~/.claude/CLAUDE.md` (33.22), in the accounts'
    /// order (none whose folder is `~/.claude` itself).
    pub fn instructions(&self) -> Vec<AccountInstructions> {
        let home = self.home.as_deref();
        let dirs = self.account_dirs();
        dirs.iter()
            .filter_map(|dir| instructions::state(dir, home))
            .collect()
    }

    /// Adds the import to the `CLAUDE.md` of the account whose folder is `dir` (33.22, on the
    /// user's click: [`instructions::add`]), whatever `claude.share_instructions` says. Each
    /// account's state then, that account's `error` saying why it was not done. A folder the
    /// states leave out (one no account has, removed meanwhile, or `~/.claude` itself) gets an
    /// unreadable entry of its own saying why, for the row clicked.
    pub fn import_instructions(&self, dir: &str) -> Vec<AccountInstructions> {
        let failed = if self.account_dirs().iter().any(|d| d == dir) {
            instructions::add(Path::new(dir), self.home.as_deref()).err()
        } else {
            Some(format!("No Claude account has the folder {dir}"))
        };
        let mut states = self.instructions();
        match states.iter_mut().find(|s| s.config_dir == dir) {
            Some(state) => state.error = failed.or(state.error.take()),
            None => states.push(AccountInstructions {
                config_dir: dir.to_owned(),
                state: InstructionsState::Unreadable,
                error: failed,
            }),
        }
        states
    }

    fn current(&self) -> MutexGuard<'_, (Settings, Option<String>)> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The settings in use, and why the file was ignored, if it was.
    pub fn get(&self) -> (Settings, Option<String>) {
        self.current().clone()
    }

    /// The `<plugin>.<id>` commands of the plugins in use (31.2d).
    fn plugin_commands(&self) -> Vec<String> {
        let commands = self.plugin_commands.lock();
        commands.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Takes the `<plugin>.<id>` commands of the plugins in use (31.2d), read again; whether
    /// they changed, and with them the keymap's problems.
    pub fn set_plugin_commands(&self, commands: Vec<String>) -> bool {
        let known = self.plugin_commands.lock();
        let mut known = known.unwrap_or_else(PoisonError::into_inner);
        let changed = *known != commands;
        *known = commands;
        changed
    }

    /// The `settings` message for `settings`, with the keymap's problems: a plugin's command is
    /// known while the plugin is in use ([`message`]).
    pub fn message(&self, settings: Settings) -> Control {
        message(settings, &self.plugin_commands())
    }

    /// [`Store::set_with`] where no space uses an account.
    #[cfg(test)]
    pub fn set(&self, settings: Settings) -> Result<Settings, String> {
        self.set_with(settings, &|_| None, &|_| None)
    }

    /// Checks and saves `settings`, which are then in use. Nothing changes on a failure. A
    /// Claude account's folder must exist when it is new; one whose folder `using` names a
    /// space of (22.5) cannot be removed. So with a gh config folder (24.13) and `using_gh`.
    /// (Both lock the spaces: they are never locked before the settings. Not generic: every
    /// caller shares one copy, whose coverage the tests give.)
    pub fn set_with(
        &self,
        settings: Settings,
        using: &dyn Fn(&str) -> Option<String>,
        using_gh: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Settings, String> {
        self.set_in(&mut self.current(), settings, using, using_gh)
    }

    /// [`Store::set_with`], with the settings already locked. A new account's folder must not
    /// be one still being deleted (32.8n): its account was removed, and it goes.
    fn set_in(
        &self,
        current: &mut MutexGuard<'_, (Settings, Option<String>)>,
        mut settings: Settings,
        using: &dyn Fn(&str) -> Option<String>,
        using_gh: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Settings, String> {
        tidy(&mut settings, &self.plugin_commands());
        check(&settings)?;
        rules::check(&settings.agents.alert_rules, &current.0.agents.alert_rules)?;
        let known = &current.0.claude.accounts;
        for account in &settings.claude.accounts {
            if known.iter().all(|a| a.config_dir != account.config_dir) {
                let dir = &account.config_dir;
                if self.is_deleting(dir) {
                    return Err(format!(
                        "{dir} is being deleted: its account was removed, and it cannot be added again"
                    ));
                }
                spaces::claude_config_dir(Some(dir.clone()), true)?;
            }
        }
        let kept = |dir: &str| settings.claude.accounts.iter().any(|a| a.config_dir == dir);
        for gone in known.iter().filter(|a| !kept(&a.config_dir)) {
            if let Some(space) = using(&gone.config_dir) {
                let name = &gone.name;
                return Err(format!(
                    "{name} is the Claude account of the space {space}: choose another one for it first"
                ));
            }
        }
        let (known, dirs) = (&current.0.gh.config_dirs, &settings.gh.config_dirs);
        for dir in dirs.iter().filter(|dir| !known.contains(dir)) {
            spaces::gh_config_dir(Some(dir.clone()), true)?;
        }
        for gone in known.iter().filter(|dir| !dirs.contains(dir)) {
            if let Some(space) = using_gh(gone) {
                return Err(format!(
                    "The GitHub account of the space {space} is in {gone}: choose another one for it first"
                ));
            }
        }
        settle(&mut settings);
        mark(&mut settings, &self.accounts);
        let before = current.0.claude.clone();
        let saved = self.save_in(current, settings)?;
        // Turned on, every account; else the accounts new here (33.22).
        let claude = &saved.claude;
        if claude.share_instructions {
            let new = |a: &&Account| {
                !before.share_instructions
                    || before.accounts.iter().all(|b| b.config_dir != a.config_dir)
            };
            let dirs = claude.accounts.iter().filter(new);
            self.ensure_in(dirs.map(|a| a.config_dir.as_str()));
        }
        Ok(saved)
    }

    /// Adds the Claude account `name` (22.3, D22.1) with a new folder of its own, made private
    /// (0700) in [`Store::accounts`] and named after it ([`slug`]). Refused, with nothing made,
    /// when the name has no letter or digit, when the folder is there already, or when the
    /// account would not be saved (its name taken).
    pub fn create_account(&self, name: &str) -> Result<Settings, String> {
        let slug = slug(name);
        if slug.is_empty() {
            return Err(format!(
                "{name:?} cannot name a folder: give the account a letter or a digit"
            ));
        }
        let dir = self.accounts.join(&slug);
        let config_dir = dir.to_str().ok_or("Hive's folder is no text")?.to_owned();
        let mut current = self.current();
        let mut settings = current.0.clone();
        let account = Account {
            name: name.to_owned(),
            config_dir,
            hive_folder: true,
        };
        settings.claude.accounts.push(account);
        check(&settings)?;
        let made = crate::mode::folder(DirBuilder::new().recursive(true), 0o700)
            .create(&self.accounts)
            .and_then(|()| crate::mode::folder(&mut DirBuilder::new(), 0o700).create(&dir));
        made.map_err(|err| match err.kind() {
            io::ErrorKind::AlreadyExists => format!(
                "{} exists already: give the account another name",
                dir.display()
            ),
            _ => format!("Cannot make {}: {err}", dir.display()),
        })?;
        settle(&mut settings);
        let saved = self.save_in(&mut current, settings).inspect_err(|_| {
            // Saved nothing: the empty folder just made goes too.
            let _ = std::fs::remove_dir(&dir);
        })?;
        // Its `CLAUDE.md` imports the user's (33.22).
        if saved.claude.share_instructions {
            self.ensure_in(dir.to_str().into_iter());
        }
        Ok(saved)
    }

    /// Keeps whether `language`'s server may run in the followed project `project` (30.2a, Q4;
    /// 38.21d), or without one whether the project is refused as a whole; the settings then in
    /// use. An answer for one language against the project's one answer for all (`code`) takes
    /// that one's place, and the `others` get by name what it said: every other language when
    /// one is allowed where all were refused; when one is refused where all were allowed, those
    /// the old "allowed" was about, never as a yes of their own ([`ProjectSettings::BEFORE`]).
    /// So an older Hive, which reads `code` alone, asks. The refusal of the project lifted,
    /// each language is asked about again: only what was refused by name stays.
    pub fn trust(
        &self,
        project: &str,
        language: Option<&str>,
        others: &[String],
        allowed: bool,
    ) -> Result<Settings, String> {
        let mut current = self.current();
        let mut settings = current.0.clone();
        let entry = settings.projects.entry(project.to_owned()).or_default();
        let against = entry.code == Some(!allowed);
        match language {
            Some(language) => {
                if against {
                    entry.code = None;
                    let said: serde_json::Value = match allowed {
                        true => false.into(),
                        false => ProjectSettings::BEFORE.into(),
                    };
                    if allowed {
                        for answer in entry.code_languages.values_mut() {
                            *answer = false.into();
                        }
                    }
                    for other in others {
                        let answer = entry.code_languages.entry(other.clone());
                        answer.or_insert_with(|| said.clone());
                    }
                }
                (entry.code_languages).insert(language.to_owned(), allowed.into());
            }
            None if !allowed => entry.code = Some(false),
            None if against => {
                entry.code = None;
                (entry.code_languages)
                    .retain(|_, answer| *answer != true && *answer != ProjectSettings::BEFORE);
            }
            None => {}
        }
        check(&settings)?;
        self.save_in(&mut current, settings)
    }

    /// Writes the `answers` of the change of 38.21e ([`crate::code::change`]), each only where what
    /// was said before still stands, then has `record` say it was done; whether the settings
    /// changed. All or nothing: a file that was ignored stays the user's to mend, and when `record`
    /// fails the settings are again what they were.
    pub fn change_code(
        &self,
        answers: Answers,
        record: &dyn Fn() -> Result<(), String>,
    ) -> Result<bool, String> {
        let mut current = self.current();
        if let Some(ignored) = &current.1 {
            return Err(ignored.clone());
        }
        let before = current.0.clone();
        let mut settings = before.clone();
        for (id, answers) in answers {
            // One forgotten meanwhile gets none.
            let mut project = settings.projects.get_mut(&id);
            for (language, answer) in answers {
                let project = project.as_mut().filter(|p| change::stands(p, &language));
                project.map(|project| project.code_languages.insert(language, answer));
            }
        }
        // Not written when nothing changes: a file is never made of the defaults.
        let changes = settings != before;
        if changes {
            check(&settings)?;
            self.save_in(&mut current, settings)?;
        }
        let Err(why) = record() else {
            return Ok(changes);
        };
        let back = changes.then(|| self.save_in(&mut current, before));
        match back.and_then(Result::err) {
            Some(left) => Err(format!("{why}; and the settings stay changed: {left}")),
            None => Err(why),
        }
    }

    /// Removes the Claude account whose folder is `dir` (22.3), as [`Store::set_with`] would
    /// (refused, before anything is deleted, when `using` names a space of it, 22.5), then
    /// deletes the folder when `delete` and Hive made it (sessions, settings and skills; never
    /// credentials kept elsewhere, #45). The settings then in use, and why the folder could not
    /// be deleted. Refused, with nothing removed, for a folder Hive did not make.
    pub fn remove_account(
        &self,
        dir: &str,
        delete: bool,
        using: &dyn Fn(&str) -> Option<String>,
    ) -> Result<(Settings, Option<String>), String> {
        let (settings, aside) = self.take_account(dir, delete, using)?;
        let why = match aside {
            Ok(Some(aside)) => self.delete_aside(dir, &aside),
            Ok(None) => None,
            Err(why) => Some(why),
        };
        Ok((settings, why))
    }

    /// [`Store::remove_account`] but the delete: the settings then in use, and the folder set
    /// aside to delete (`None`: not to delete) or why it could not be. With the settings locked
    /// throughout, so no save meanwhile finds the account gone and its folder still there.
    fn take_account(
        &self,
        dir: &str,
        delete: bool,
        using: &dyn Fn(&str) -> Option<String>,
    ) -> Result<(Settings, Result<Option<PathBuf>, String>), String> {
        if delete && !own(&self.accounts, dir) {
            return Err(format!("Hive did not make {dir}: it is never deleted"));
        }
        let mut current = self.current();
        let mut settings = current.0.clone();
        let before = settings.claude.accounts.len();
        settings.claude.accounts.retain(|a| a.config_dir != dir);
        if settings.claude.accounts.len() == before {
            return Err(format!("No Claude account has the folder {dir}"));
        }
        // Another account spelling the same folder otherwise keeps it (and its spaces use it).
        let same = |a: &&Account| Path::new(&a.config_dir) == Path::new(dir);
        if let Some(other) = settings
            .claude
            .accounts
            .iter()
            .find(same)
            .filter(|_| delete)
        {
            let other = &other.name;
            return Err(format!(
                "{other} has the folder {dir} too: it is not deleted"
            ));
        }
        // The gh config folders stay as they are: none is removed.
        let settings = self.set_in(&mut current, settings, using, &|_| None)?;
        let aside = match delete {
            true => self.set_aside(dir).map(Some),
            false => Ok(None),
        };
        Ok((settings, aside))
    }

    /// Moves the folder `dir`, one Hive made, aside in [`Store::accounts`] under a hidden name
    /// no account folder has ([`slug`]), to delete it there (32.8n): a delete cut short (the
    /// service ending) never keeps a new account of that name from being made. Not followed
    /// when it is a link: only the link moves. Why it could not be, with nothing moved.
    fn set_aside(&self, dir: &str) -> Result<PathBuf, String> {
        let name = Path::new(dir).file_name().unwrap_or_default();
        let n = ASIDE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = format!(".{}.deleting-{}-{n}", name.display(), std::process::id());
        let aside = self.accounts.join(name);
        std::fs::rename(dir, &aside).map_err(|err| format!("Cannot delete {dir}: {err}"))?;
        let deleting = (PathBuf::from(dir), aside.clone());
        self.deleting_dirs().push(deleting);
        Ok(aside)
    }

    /// Deletes `aside`, the folder `dir` set aside ([`Store::set_aside`]); why it could not be.
    /// `dir` may then be an account's folder again.
    fn delete_aside(&self, dir: &str, aside: &Path) -> Option<String> {
        let deleted = std::fs::remove_dir_all(aside);
        self.deleting_dirs().retain(|(_, at)| at != aside);
        let left = aside.display();
        let why = deleted.err();
        why.map(|err| format!("Cannot delete {dir}: {err} (what is left is in {left})"))
    }

    fn deleting_dirs(&self) -> MutexGuard<'_, Vec<(PathBuf, PathBuf)>> {
        self.deleting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the folder `dir` is still being deleted, its account removed (32.8n).
    fn is_deleting(&self, dir: &str) -> bool {
        self.deleting_dirs()
            .iter()
            .any(|(d, _)| d == Path::new(dir))
    }

    /// Whether a removed account's folder is still being deleted (32.8n): the service waits for
    /// it as it ends.
    pub fn deleting(&self) -> bool {
        !self.deleting_dirs().is_empty()
    }

    /// Every Claude account's config folder but the default one's.
    pub fn account_dirs(&self) -> Vec<String> {
        let current = self.current();
        let accounts = current.0.claude.accounts.iter();
        accounts.map(|a| a.config_dir.clone()).collect()
    }

    /// The gh config folders (24.13) besides `gh`'s own.
    pub fn gh_dirs(&self) -> Vec<String> {
        self.current().0.gh.config_dirs.clone()
    }

    /// `dir` when it is one of the accounts' folders; else `None`, the default account (a
    /// space's account, 22.5, may name a folder no account has any more in a hand-edited file).
    pub fn known(&self, dir: Option<String>) -> Option<String> {
        dir.filter(|dir| self.account_dirs().contains(dir))
    }

    /// The Claude config folder a new terminal gets: the `asked` account's, which must be one
    /// of the accounts, else its `space`'s (22.5; `None`: the default account).
    pub fn claude_dir(
        &self,
        asked: Option<AccountDir>,
        space: Option<String>,
    ) -> Result<Option<String>, String> {
        match asked.map(|a| a.config_dir) {
            None => Ok(self.known(space)),
            Some(None) => Ok(None),
            Some(Some(dir)) if self.account_dirs().contains(&dir) => Ok(Some(dir)),
            Some(Some(dir)) => Err(format!("No Claude account has the folder {dir}")),
        }
    }

    /// The name of the account whose config folder is `dir` (21.7): `None`, or a folder no
    /// account has any more, is the default account's, as configured (21.4).
    pub fn account_name(&self, dir: Option<&str>) -> String {
        let current = self.current();
        let mut accounts = current.0.claude.accounts.iter();
        let named = dir.and_then(|dir| accounts.find(|a| a.config_dir == dir));
        let default = || default_name(&current.0.claude).to_owned();
        named.map_or_else(default, |a| a.name.clone())
    }

    /// Makes an account of each Claude config folder spaces had before accounts existed
    /// (12.2), given as `(space name, folder)`, unless an account has it already; each is
    /// named after its space. Adds each gh config folder spaces had before 24.13 (`gh`) to the
    /// settings' when they do not have it. Nothing is saved while the settings file is ignored
    /// (saving would replace it): the warning is returned.
    pub fn migrate(&self, legacy: Vec<(String, String)>, gh: Vec<String>) -> Result<(), String> {
        let mut current = self.current();
        if let Some(warning) = &current.1 {
            return Err(warning.clone());
        }
        let mut settings = current.0.clone();
        let claude = &mut settings.claude;
        for (name, config_dir) in legacy {
            // As every account folder is kept (22.2).
            let config_dir = spaces::trimmed(&config_dir).to_owned();
            if claude.accounts.iter().all(|a| a.config_dir != config_dir) {
                let name = free_name(claude, &name);
                let hive_folder = own(&self.accounts, &config_dir);
                claude.accounts.push(Account {
                    name,
                    config_dir,
                    hive_folder,
                });
            }
        }
        let dirs = &mut settings.gh.config_dirs;
        for dir in gh {
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
        if settings == current.0 {
            return Ok(());
        }
        check(&settings)?;
        self.save_in(&mut current, settings).map(drop)
    }

    /// Saves `settings` and makes them `current` (held by the caller). Nothing changes on a
    /// failure.
    fn save_in(
        &self,
        current: &mut (Settings, Option<String>),
        settings: Settings,
    ) -> Result<Settings, String> {
        save(&self.file, &settings)
            .map_err(|err| format!("Cannot save {}: {err}", self.file.display()))?;
        *current = (settings.clone(), None);
        Ok(settings)
    }

    /// The settings file.
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// The settings file, written with the settings in use when there is none yet (to be
    /// opened in an editor). An existing file is left alone, even an ignored one.
    pub fn ensure_file(&self) -> io::Result<&Path> {
        let current = self.current();
        if !self.file.exists() {
            save(&self.file, &current.0)?;
        }
        Ok(&self.file)
    }

    /// Rule 2's silence (`hive::states`): how long a working agent's terminal stays quiet
    /// before the agent waits for you.
    pub fn silence(&self) -> Duration {
        Duration::from_secs(self.current().0.agents.silence_secs.into())
    }

    /// How long an agent is in one command before it looks stuck (37.6, `hive::spans`).
    pub fn long_command(&self) -> Duration {
        Duration::from_secs(60 * u64::from(self.current().0.agents.long_command_mins))
    }

    /// The user's own alert rules that are on (37.9).
    pub fn alert_rules(&self) -> Vec<Rule> {
        rules::active(&self.current().0.agents.alert_rules, self.home.as_deref())
    }

    /// Whether the computer is kept awake while agents work (17.17).
    pub fn keep_awake(&self) -> bool {
        self.current().0.agents.keep_awake
    }

    /// Whether Claude's Ctrl+G opens the prompt in Hive (38.11).
    pub fn prompt_in_hive(&self) -> bool {
        self.current().0.agents.prompt_in_hive
    }

    /// Drops the settings of the project `id` (9.28): the settings then in use, or `None` when
    /// it had none (nothing is written). Under one lock, so a save meanwhile is not undone.
    pub fn forget(&self, id: &str) -> Result<Option<Settings>, String> {
        let mut current = self.current();
        let mut settings = current.0.clone();
        if settings.projects.remove(id).is_none() {
            return Ok(None);
        }
        self.save_in(&mut current, settings).map(Some)
    }

    /// The scripts of the project `id` (none when it has no settings).
    pub fn scripts(&self, id: &str) -> ProjectScripts {
        let current = self.current();
        let project = current.0.projects.get(id);
        project.map(|p| p.scripts.clone()).unwrap_or_default()
    }
}

/// The terminal font defaults Hive shipped before themes (before 7.11, then until 30.5). A file
/// saved then and still holding one gets the theme's (Q4): it was saved with a default, not
/// chosen. In a later file the same family is the user's choice (one without Twemoji, 36.8).
const OLD_FONT_DEFAULTS: [&str; 2] = [
    "\"IBM Plex Mono\", monospace",
    "\"Hive Mono\", \"Symbols Nerd Font\", monospace",
];
/// The terminal font size Hive shipped before themes; a file holding it gets the theme's.
const OLD_FONT_SIZE_DEFAULT: u32 = 13;

/// The settings of a new install (33.20): the defaults, on Hive Dark and Hive Light. A file that
/// is there keeps its theme: the keys it does not name are the defaults', One Dark and One Light;
/// so does an install that has been used with no settings file ([`Store::open`]).
pub fn new_install() -> Settings {
    let mut settings = Settings::default();
    settings.appearance.theme = hive_protocol::theme::HIVE_DARK.into();
    settings.appearance.dark_theme = hive_protocol::theme::HIVE_DARK.into();
    settings.appearance.light_theme = hive_protocol::theme::HIVE_LIGHT.into();
    settings
}

/// The settings in `file`, and its `claude.account` when it has one (the account selected
/// before 22.5; `Some(None)`: the default one, or a folder no account has).
fn read(file: &Path) -> io::Result<(Settings, Option<Option<String>>)> {
    let bytes = read_limited(&mut std::fs::File::open(file)?, FILE_LIMIT)?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
    let selected = value
        .get("claude")
        .and_then(|c| c.get("account"))
        .map(|a| a.as_str().map(|dir| spaces::trimmed(dir).to_owned()));
    // Every file saved since themes (30.5) names its dark theme.
    let before_themes = value.pointer("/appearance/dark_theme").is_none();
    let mut settings: Settings = serde_json::from_value(value).map_err(io::Error::other)?;
    // No plugin is read yet: their entries stay as written until the next save.
    tidy(&mut settings, &[]);
    check(&settings).map_err(io::Error::other)?;
    // Compared as both are kept (22.2): `/x/` and `/x` are one folder.
    let accounts = &settings.claude.accounts;
    let selected =
        selected.map(|dir| dir.filter(|dir| accounts.iter().any(|a| a.config_dir == *dir)));
    settle(&mut settings);
    if before_themes {
        let terminal = &mut settings.terminal;
        let old = |family: &String| OLD_FONT_DEFAULTS.contains(&family.as_str());
        terminal.font_family = terminal.font_family.take().filter(|family| !old(family));
        terminal.font_size = terminal
            .font_size
            .filter(|&size| size != OLD_FONT_SIZE_DEFAULT);
    }
    Ok((settings, selected))
}

/// A new install's first start (33.20), before it writes anything else: when `fresh`, its
/// themes go to `file` ([`write_new_install`]), so a start that stops early never leaves an
/// install that has run with no settings. A failure is only logged: the start goes on, on them.
pub fn first_start(file: &Path, fresh: bool) {
    if let Err(err) = fresh.then(|| write_new_install(file)).transpose() {
        eprintln!(
            "hive: warning: cannot write a new install's themes to {}: {err}",
            file.display()
        );
    }
}

/// Writes a settings file naming only a new install's themes (the rest stays the defaults', so
/// a later version's defaults still apply to it), and only where nothing is: not a file, not a
/// link, even a dangling one. `Ok(false)`: something was there.
pub fn write_new_install(file: &Path) -> io::Result<bool> {
    // Not followed, so a dangling link counts. A name it cannot look at is tried all the same:
    // writing it says why it cannot.
    if std::fs::symlink_metadata(file).is_ok() {
        return Ok(false);
    }
    let appearance = new_install().appearance;
    let json = format!(
        "{:#}",
        serde_json::json!({ "appearance": {
            "theme": appearance.theme,
            "dark_theme": appearance.dark_theme,
            "light_theme": appearance.light_theme,
        }})
    );
    file.parent().map_or(Ok(()), std::fs::create_dir_all)?;
    let aside = file.with_extension("new");
    // A leftover could have looser permissions; a new file never shows the contents to others.
    let _ = std::fs::remove_file(&aside);
    let written = crate::mode::create(std::fs::File::options().write(true).create_new(true), 0o600)
        .open(&aside)
        .and_then(|mut out| io::Write::write_all(&mut out, json.as_bytes()));
    let published = written.and_then(|()| publish(&aside, file));
    let _ = std::fs::remove_file(&aside);
    published
}

/// `aside` becomes `file` in one step that never replaces one made meanwhile (a hard link fails
/// on an existing name, where a rename would replace it). `Ok(false)`: one was made. Where the
/// file system has no hard links (FAT, exFAT, some network mounts), `file` is created only if
/// absent and written in place: never over another, though a stop midway can leave it short.
fn publish(aside: &Path, file: &Path) -> io::Result<bool> {
    publish_with(aside, file, &|from, to| std::fs::hard_link(from, to))
}

/// [`publish`] with its link step given, one function for every caller (a generic one would be
/// one copy per caller, each covered alone).
fn publish_with(
    aside: &Path,
    file: &Path,
    link: &dyn Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<bool> {
    let exists = |err: &io::Error| err.kind() == io::ErrorKind::AlreadyExists;
    match link(aside, file) {
        Ok(()) => Ok(true),
        Err(err) if exists(&err) => Ok(false),
        Err(err) if !no_links(&err) => Err(err),
        Err(_) => {
            let contents = std::fs::read(aside)?;
            let created =
                crate::mode::create(std::fs::File::options().write(true).create_new(true), 0o600)
                    .open(file);
            match created {
                Ok(mut out) => io::Write::write_all(&mut out, &contents).map(|()| true),
                Err(err) if exists(&err) => Ok(false),
                Err(err) => Err(err),
            }
        }
    }
}

/// Whether a hard link failed because the file system has none: `Unsupported`, or a refusal
/// (EPERM on FAT and exFAT, some network mounts).
fn no_links(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::Unsupported | io::ErrorKind::PermissionDenied
    )
}

fn save(file: &Path, settings: &Settings) -> io::Result<()> {
    let json = serde_json::to_vec_pretty(settings)?;
    if json.len() as u64 > FILE_LIMIT {
        return Err(io::Error::other(format!(
            "the settings are larger than {FILE_LIMIT} bytes"
        )));
    }
    file.parent().map_or(Ok(()), std::fs::create_dir_all)?;
    write_atomic(file, &json, 0o600)
}

/// The `settings` message for `settings`, with the keymap's problems (28.7) and the alert rules'
/// (37.9): a bad entry is ignored and listed, never a refused file. `plugins`: the `<plugin>.<id>`
/// commands of the plugins in use (31.2d), which the keymap may bind.
pub fn message(settings: Settings, plugins: &[String]) -> Control {
    let mut problems = keymap::check(&settings.keymap, keymap::CURRENT, plugins);
    problems.extend(rules::problems(&settings.agents.alert_rules));
    Control::Settings { settings, problems }
}

/// Each account's folder without trailing separators ([`spaces::trimmed`], 22.2), as a space
/// names it: before [`check`], which would take `/x/` for a blank or padded folder. The
/// keymap's valid entries in one form (28.7, [`keymap::normalize`]), `plugins` its known plugin
/// commands.
fn tidy(settings: &mut Settings, plugins: &[String]) {
    keymap::normalize(&mut settings.keymap, keymap::CURRENT, plugins);
    for account in &mut settings.claude.accounts {
        account.config_dir = spaces::trimmed(&account.config_dir).to_owned();
    }
    for dir in &mut settings.gh.config_dirs {
        *dir = spaces::trimmed(dir).to_owned();
    }
}

fn settle(settings: &mut Settings) {
    let claude = &mut settings.claude;
    if claude.default_name.is_empty() {
        claude.default_name = DEFAULT_ACCOUNT.to_owned();
    }
}

/// Marks each Claude account whose folder Hive made (22.3): [`own`] in `accounts`.
fn mark(settings: &mut Settings, accounts: &Path) {
    for account in &mut settings.claude.accounts {
        account.hive_folder = own(accounts, &account.config_dir);
    }
}

/// Whether `dir` is a folder Hive makes for an account (22.3): right in `accounts`, named as
/// [`slug`] names one (so never `..`), and spelled exactly as Hive spells it: another spelling
/// of the same folder (`work/`, `//work`, `/./work`) is not, so it never deletes the folder of
/// the account spelled the usual way.
fn own(accounts: &Path, dir: &str) -> bool {
    let name = Path::new(dir).file_name().and_then(|n| n.to_str());
    name.is_some_and(|n| slug(n) == n && accounts.join(n).as_os_str() == OsStr::new(dir))
}

/// The folder name of an account named `name` (22.3): its letters and digits, lowercase, any
/// run of other characters one `-` between them (`Work 2` is `work-2`); empty when it has none.
fn slug(name: &str) -> String {
    let mut slug = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_end_matches('-').to_owned()
}

/// `name`, or `name 2`, `name 3`… when an account, or the default one, has it.
fn free_name(claude: &ClaudeSettings, name: &str) -> String {
    let accounts = &claude.accounts;
    let taken = |n: &str| n == default_name(claude) || accounts.iter().any(|a| a.name == n);
    // One of these is free: there are more of them than accounts.
    let names = (1..=accounts.len() + 2).map(|n| match n {
        1 => name.to_owned(),
        n => format!("{name} {n}"),
    });
    names.into_iter().find(|n| !taken(n)).unwrap_or_default()
}

/// The default account's name (21.4): [`DEFAULT_ACCOUNT`] while it is empty.
fn default_name(claude: &ClaudeSettings) -> &str {
    match claude.default_name.as_str() {
        "" => DEFAULT_ACCOUNT,
        name => name,
    }
}

/// The Claude accounts (12.2): each name as a space's (`spaces::name_of`), unique and not the
/// default account's (its own name checked the same way, 21.4, or empty); each folder as a
/// space's was (absolute, printable), unique. Neither with spaces around it.
fn accounts(claude: &ClaudeSettings) -> Result<(), String> {
    let accounts = &claude.accounts;
    let default = &claude.default_name;
    if !default.is_empty() && spaces::name_of("the default account", default)? != *default {
        return Err(format!(
            "The default account's name {default:?} has spaces around it"
        ));
    }
    if accounts.len() > ACCOUNT_LIMIT {
        return Err(format!("At most {ACCOUNT_LIMIT} accounts can be added"));
    }
    for (i, account) in accounts.iter().enumerate() {
        let (name, dir) = (&account.name, &account.config_dir);
        if spaces::name_of("the account", name)? != *name {
            return Err(format!("The account name {name:?} has spaces around it"));
        }
        if spaces::claude_config_dir(Some(dir.clone()), false)?.as_ref() != Some(dir) {
            return Err(format!(
                "The Claude config folder of {name} is blank or has spaces around it"
            ));
        }
        let before = &accounts[..i];
        if name == default_name(claude) || before.iter().any(|a| a.name == *name) {
            return Err(format!("Another account is named {name}"));
        }
        if before.iter().any(|a| a.config_dir == *dir) {
            return Err(format!(
                "Another account has the Claude config folder {dir}"
            ));
        }
    }
    Ok(())
}

/// The gh config folders (24.13): at most [`ACCOUNT_LIMIT`], each checked as a space's
/// account's folder (absolute, printable), without spaces around it, and unique.
fn gh_folders(gh: &GhSettings) -> Result<(), String> {
    let dirs = &gh.config_dirs;
    if dirs.len() > ACCOUNT_LIMIT {
        return Err(format!(
            "At most {ACCOUNT_LIMIT} gh config folders can be added"
        ));
    }
    for (i, dir) in dirs.iter().enumerate() {
        if spaces::gh_config_dir(Some(dir.clone()), false)?.as_ref() != Some(dir) {
            return Err(format!(
                "The gh config folder {dir:?} is blank or has spaces around it"
            ));
        }
        if dirs[..i].contains(dir) {
            return Err(format!("The gh config folder {dir} is there twice"));
        }
    }
    Ok(())
}

/// The remote hosts (26.17) and the Hives joined there (29.12): at most [`HOST_LIMIT`] in all,
/// each alias one `ssh` may be given ([`check_host`]), each owner a login name
/// ([`check_login`]), and each name (a joined one's `<owner>@<alias>`) once.
fn hosts(remote: &RemoteSettings) -> Result<(), String> {
    if remote.hosts.len() + remote.joined.len() > HOST_LIMIT {
        return Err(format!("At most {HOST_LIMIT} hosts can be added"));
    }
    let mut names: Vec<String> = Vec::new();
    for host in &remote.hosts {
        check_host(host)?;
        names.push(host.clone());
    }
    for joined in &remote.joined {
        check_host(&joined.alias)?;
        check_login(&joined.owner)?;
        names.push(joined.name());
    }
    for (i, name) in names.iter().enumerate() {
        if names[..i].contains(name) {
            return Err(format!("The host {name} is there twice"));
        }
    }
    Ok(())
}

/// Every value within its range, with a message naming the first that is not.
pub fn check(settings: &Settings) -> Result<(), String> {
    accounts(&settings.claude)?;
    gh_folders(&settings.gh)?;
    hosts(&settings.remote)?;
    range(
        "remote.keep_minutes",
        settings.remote.keep_minutes,
        1,
        10_080,
    )?;
    let terminal = &settings.terminal;
    if let Some(size) = terminal.font_size {
        range("terminal.font_size", size, 8, 32)?;
    }
    range("terminal.scrollback", terminal.scrollback, 1000, 100_000)?;
    range(
        "notifications.volume",
        settings.notifications.volume,
        0,
        100,
    )?;
    range(
        "notifications.command_secs",
        settings.notifications.command_secs,
        0,
        3600,
    )?;
    range(
        "notifications.away_minutes",
        settings.notifications.away_minutes,
        0,
        240,
    )?;
    range("agents.silence_secs", settings.agents.silence_secs, 2, 60)?;
    let long = settings.agents.long_command_mins;
    range("agents.long_command_mins", long, 5, 240)?;
    code(&settings.code)?;
    plugins(&settings.plugins)?;
    if let Some(family) = &terminal.font_family {
        text("terminal.font_family", family)?;
    }
    let appearance = &settings.appearance;
    // `system` is an id too: no theme file can take it from the setting.
    for (name, id) in [
        ("appearance.theme", &appearance.theme),
        ("appearance.dark_theme", &appearance.dark_theme),
        ("appearance.light_theme", &appearance.light_theme),
    ] {
        if !theme::is_id(id) {
            return Err(format!(
                "{name} must be a theme's id: lower case letters, digits, '.' (a plugin's theme), '_' and '-', at most {} characters",
                theme::NAME_LIMIT
            ));
        }
    }
    if let Some(base) = &settings.worktrees.default_base {
        text("worktrees.default_base", base)?;
    }
    for (id, project) in &settings.projects {
        let at = format!("projects.{id}.code_languages");
        if project.code_languages.len() > CODE_LANGUAGES {
            return Err(format!("{at} must name at most {CODE_LANGUAGES} languages"));
        }
        for id in project.code_languages.keys() {
            language(&at, id)?;
        }
        let scripts = &project.scripts;
        let name = |what: &str| format!("projects.{id}.scripts.{what}");
        let optional = [("setup", &scripts.setup), ("archive", &scripts.archive)];
        for (what, value) in optional {
            value
                .as_deref()
                .map_or(Ok(()), |v| script(&name(what), v))?;
        }
        for (i, run) in scripts.run.iter().enumerate() {
            text(&name("run.name"), &run.name)?;
            script(&name("run.command"), &run.command)?;
            if scripts.run[..i].iter().any(|r| r.name == run.name) {
                let run = &run.name;
                return Err(format!("{} {run:?} is used twice", name("run.name")));
            }
        }
    }
    Ok(())
}

/// Each plugin's own settings (31.2g, Q10): at most [`crate::plugins::PLUGIN_LIMIT`] plugins
/// by their ids, each at most [`crate::plugins::manifest::SETTING_LIMIT`] keys that are ids,
/// each value a boolean, a finite number or a text of a `text` setting. Their declared types
/// and ranges are the plugin's to say: `get-setting` reads a value that does not fit as its
/// default.
fn plugins(
    plugins: &std::collections::BTreeMap<String, hive_protocol::plugin::PluginSettings>,
) -> Result<(), String> {
    use crate::plugins::{PLUGIN_LIMIT, is_id, manifest};
    use serde_json::Value as Json;
    if plugins.len() > PLUGIN_LIMIT {
        return Err(format!("plugins must hold at most {PLUGIN_LIMIT} plugins"));
    }
    for (id, entry) in plugins {
        let at = format!("plugins.{}", crate::plugins::clip(id));
        if !is_id(id) {
            return Err(format!("{at} is not a plugin's id"));
        }
        if entry.settings.len() > manifest::SETTING_LIMIT {
            let most = manifest::SETTING_LIMIT;
            return Err(format!("{at}.settings must hold at most {most} settings"));
        }
        for (key, value) in &entry.settings {
            let fits = match value {
                // JSON has no number that is not finite.
                Json::Bool(_) | Json::Number(_) => true,
                Json::String(text) => manifest::is_text_setting(text),
                _ => false,
            };
            if !is_id(key) || !fits {
                let key = crate::plugins::clip(key);
                return Err(format!(
                    "{at}.settings.{key} must be a setting's id with true, false, a number or a text of at most {} bytes",
                    manifest::TEXT_SETTING_LIMIT
                ));
            }
        }
    }
    Ok(())
}

/// The most language servers of the settings' own (30.2a), of file patterns each, and of
/// arguments each.
const CODE_SERVERS: usize = 32;
const CODE_FILES: usize = 32;
const CODE_ARGS: usize = 64;
/// The longest program or argument of a server.
const CODE_TEXT: usize = 4096;

/// The most languages a project has an answer for (38.21d).
const CODE_LANGUAGES: usize = 256;

/// Code intelligence's settings (30.2a): the limits in their ranges, language ids of letters,
/// digits, `-` and `_`, and servers with a program, file patterns and arguments within their
/// limits.
fn code(code: &hive_protocol::CodeSettings) -> Result<(), String> {
    range("code.max_servers", code.max_servers, 1, 16)?;
    range("code.memory_mib", code.memory_mib, 256, 65_536)?;
    range("code.idle_minutes", code.idle_minutes, 1, 1440)?;
    for (name, off) in [
        ("code.off", &code.off),
        ("code.diagnostics_off", &code.diagnostics_off),
    ] {
        if off.len() > CODE_SERVERS * 2 {
            let most = CODE_SERVERS * 2;
            return Err(format!("{name} must name at most {most} languages"));
        }
        for id in off {
            language(name, id)?;
        }
    }
    if code.servers.len() > CODE_SERVERS {
        return Err(format!(
            "code.servers must hold at most {CODE_SERVERS} servers"
        ));
    }
    for server in &code.servers {
        self::server("code.servers", server)?;
    }
    Ok(())
}

/// A language server's entry (30.2a), named `at` in the message: the settings' own
/// (`code.servers`) or a plugin's (31.2a, `servers`).
pub fn server(at: &str, server: &hive_protocol::CodeServerSetting) -> Result<(), String> {
    language(&format!("{at}.language"), &server.language)?;
    code_files(at, &server.files)?;
    long(&format!("{at}.program"), &server.program)?;
    code_args(at, &server.args)
}

/// The file patterns `files` of `at`: 1 to [`CODE_FILES`], each `*.ext` or a file name (also a
/// plugin's `languages`, 38.21b).
pub fn code_files(at: &str, files: &[String]) -> Result<(), String> {
    if files.is_empty() || files.len() > CODE_FILES {
        return Err(format!("{at}.files must hold 1 to {CODE_FILES} patterns"));
    }
    for pattern in files {
        text(&format!("{at}.files"), pattern)?;
        if pattern.contains('/') || pattern == "*" {
            return Err(format!(
                "{at}.files: {} is not *.ext or a file name",
                shown(pattern)
            ));
        }
    }
    Ok(())
}

/// The arguments `args` of the program of `at`: at most [`CODE_ARGS`], each of at most
/// [`CODE_TEXT`] bytes without control characters.
pub fn code_args(at: &str, args: &[String]) -> Result<(), String> {
    if args.len() > CODE_ARGS {
        return Err(format!("{at}.args must hold at most {CODE_ARGS} arguments"));
    }
    for arg in args {
        if arg.len() > CODE_TEXT || arg.chars().any(char::is_control) {
            return Err(format!(
                "{at}.args: {} is too long or holds control characters",
                shown(arg)
            ));
        }
    }
    Ok(())
}

/// A language id: 1 to 64 letters, digits, `-` or `_`.
fn language(name: &str, id: &str) -> Result<(), String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if id.is_empty() || id.len() > 64 || !id.chars().all(plain) {
        return Err(format!(
            "{name}: {} is not a language id (letters, digits, - and _)",
            shown(id)
        ));
    }
    Ok(())
}

/// `value` quoted for a message, clipped first: a value of any size (or one escaped many times
/// over, such as combining marks) gives a line of bounded length.
fn shown(value: &str) -> String {
    format!("{:?}", crate::plugins::clip(value))
}

/// Not blank, at most [`CODE_TEXT`] bytes, no control characters.
fn long(name: &str, value: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        Err(format!("{name} must not be empty"))
    } else if value.len() > CODE_TEXT {
        Err(format!("{name} must be at most {CODE_TEXT} bytes"))
    } else if value.chars().any(char::is_control) {
        Err(format!("{name} must not hold control characters"))
    } else {
        Ok(())
    }
}

/// Not blank, at most [`SCRIPT_LIMIT`] bytes, no control characters but newlines and tabs.
fn script(name: &str, value: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        Err(format!("{name} must not be empty"))
    } else if value.len() > SCRIPT_LIMIT {
        Err(format!("{name} must be at most {SCRIPT_LIMIT} bytes"))
    } else if value
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        Err(format!("{name} must not hold control characters"))
    } else {
        Ok(())
    }
}

fn range(name: &str, value: u32, min: u32, max: u32) -> Result<(), String> {
    if (min..=max).contains(&value) {
        Ok(())
    } else {
        Err(format!(
            "{name} must be between {min} and {max} (got {value})"
        ))
    }
}

/// Not blank, at most [`TEXT_LIMIT`] bytes, no control characters.
fn text(name: &str, value: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        Err(format!("{name} must not be empty"))
    } else if value.len() > TEXT_LIMIT {
        Err(format!("{name} must be at most {TEXT_LIMIT} characters"))
    } else if value.chars().any(char::is_control) {
        Err(format!("{name} must not hold control characters"))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::load(tmp.path().join("hive/settings.json"));
        (tmp, store)
    }

    #[test]
    fn a_missing_file_is_a_new_installs_settings_only_where_hive_never_ran() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("hive/settings.json");
        // A new install starts on Hive Dark and Hive Light (33.20), and differs from the
        // defaults in nothing else.
        let mut expected = Settings::default();
        expected.appearance.theme = "hive-dark".into();
        expected.appearance.dark_theme = "hive-dark".into();
        expected.appearance.light_theme = "hive-light".into();
        assert_eq!(new_install(), expected);
        assert_eq!(check(&new_install()), Ok(()));
        // Used before, with no settings file: the defaults, One Dark and One Light (Q8), and
        // nothing is written.
        first_start(&file, false);
        assert!(!file.exists());
        assert_eq!(
            Store::open(file.clone(), false).get(),
            (Settings::default(), None)
        );
        // Fresh, its themes unwritten (the first start could not): a new install's all the same.
        assert_eq!(
            Store::open(file.clone(), true).get(),
            (expected.clone(), None)
        );
        assert!(!file.exists());
        // The first start writes the themes alone, privately, and leaves nothing aside; the next
        // start, no longer fresh, reads them.
        first_start(&file, true);
        let written: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let themes = serde_json::json!({"appearance": {
            "theme": "hive-dark", "dark_theme": "hive-dark", "light_theme": "hive-light"
        }});
        assert_eq!(written, themes);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let names = std::fs::read_dir(file.parent().unwrap()).unwrap().count();
        assert_eq!(names, 1);
        assert_eq!(Store::open(file.clone(), false).get(), (expected, None));
        // A file there keeps what it says, fresh or not, and is never written over.
        let mine = r#"{"agents": {"confirm_close": false}}"#;
        std::fs::write(&file, mine).unwrap();
        assert!(!write_new_install(&file).unwrap());
        first_start(&file, true);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), mine);
        let (read, warning) = Store::open(file, true).get();
        assert_eq!(warning, None);
        assert_eq!(read.appearance.theme, "one-dark");
        assert!(!read.agents.confirm_close);
    }

    #[cfg(unix)]
    #[test]
    fn a_new_installs_themes_never_replace_a_link_even_a_dangling_one() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("settings.json");
        std::os::unix::fs::symlink(tmp.path().join("nowhere.json"), &file).unwrap();
        assert!(!write_new_install(&file).unwrap());
        assert!(std::fs::symlink_metadata(&file).unwrap().is_symlink());
        assert!(!tmp.path().join("nowhere.json").exists());
    }

    #[test]
    fn a_new_installs_themes_are_published_only_where_nothing_is() {
        let tmp = tempfile::tempdir().unwrap();
        let (aside, file) = (tmp.path().join("aside"), tmp.path().join("file"));
        std::fs::write(&aside, "new").unwrap();
        // Made meanwhile: kept, and the answer says so.
        std::fs::write(&file, "mine").unwrap();
        assert!(!publish(&aside, &file).unwrap());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine");
        std::fs::remove_file(&file).unwrap();
        assert!(publish(&aside, &file).unwrap());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
        // A folder that cannot be made (a file has its name): nothing is written.
        let blocked = tmp.path().join("blocked");
        std::fs::write(&blocked, "").unwrap();
        assert!(write_new_install(&blocked.join("settings.json")).is_err());
        assert_eq!(std::fs::read_to_string(&blocked).unwrap(), "");
        // Any other failure is one.
        let gone = tmp.path().join("gone");
        let err = publish(&gone, &tmp.path().join("other")).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn where_there_are_no_hard_links_the_file_is_still_made_only_where_nothing_is() {
        let tmp = tempfile::tempdir().unwrap();
        let (aside, file) = (tmp.path().join("aside"), tmp.path().join("file"));
        std::fs::write(&aside, "new").unwrap();
        for kind in [io::ErrorKind::Unsupported, io::ErrorKind::PermissionDenied] {
            let _ = std::fs::remove_file(&file);
            let refused = |_: &Path, _: &Path| Err(io::Error::from(kind));
            assert!(publish_with(&aside, &file, &refused).unwrap(), "{kind:?}");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(&file).unwrap().permissions().mode();
                assert_eq!(mode & 0o777, 0o600);
            }
            // Made meanwhile: kept.
            std::fs::write(&file, "mine").unwrap();
            assert!(!publish_with(&aside, &file, &refused).unwrap());
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine");
        }
        // Another failure of the link is one; so is one of the fallback.
        let other = |_: &Path, _: &Path| Err(io::Error::from(io::ErrorKind::InvalidInput));
        let err = publish_with(&aside, &tmp.path().join("x"), &other).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(!tmp.path().join("x").exists());
        let refused = |_: &Path, _: &Path| Err(io::Error::from(io::ErrorKind::Unsupported));
        let gone = tmp.path().join("gone");
        let err = publish_with(&gone, &tmp.path().join("y"), &refused).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        let err = publish_with(&aside, &tmp.path().join("no/such/z"), &refused).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }

    #[cfg(unix)]
    #[test]
    fn a_new_installs_themes_that_cannot_be_written_are_still_shown() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("hive");
        std::fs::create_dir(&dir).unwrap();
        let mode = |mode| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode));
        let file = dir.join("settings.json");
        // A folder it cannot write in: no file, nothing aside, and the start goes on; a file
        // already there is left as it is, with nothing to write.
        mode(0o500).unwrap();
        let there = tmp.path().join("there");
        std::fs::create_dir(&there).unwrap();
        std::fs::write(there.join("settings.json"), "{}").unwrap();
        std::fs::set_permissions(&there, std::fs::Permissions::from_mode(0o500)).unwrap();
        assert!(!write_new_install(&there.join("settings.json")).unwrap());
        std::fs::set_permissions(&there, std::fs::Permissions::from_mode(0o700)).unwrap();
        let err = write_new_install(&file).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        first_start(&file, true);
        // A folder it cannot even look in.
        mode(0o000).unwrap();
        let err = write_new_install(&file).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        mode(0o700).unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        assert_eq!(Store::open(file, true).get(), (new_install(), None));
    }

    #[test]
    fn a_missing_file_is_the_defaults_without_a_warning() {
        let (_tmp, store) = store();
        assert_eq!(store.get(), (Settings::default(), None));
        assert_eq!(store.silence(), Duration::from_secs(5));
        assert!(store.keep_awake());
        assert!(store.prompt_in_hive());
    }

    #[test]
    fn saved_settings_are_used_and_read_back_private() {
        let (tmp, store) = store();
        let mut settings = Settings::default();
        settings.agents.silence_secs = 12;
        settings.agents.keep_awake = false;
        settings.agents.prompt_in_hive = false;
        settings.worktrees.default_base = Some("dev".into());
        assert_eq!(store.set(settings.clone()), Ok(settings.clone()));
        assert_eq!(store.get(), (settings.clone(), None));
        assert_eq!(store.silence(), Duration::from_secs(12));
        assert!(!store.keep_awake());
        assert!(!store.prompt_in_hive());
        let file = tmp.path().join("hive/settings.json");
        #[cfg(unix)]
        assert_eq!(
            crate::mode::of(&std::fs::metadata(&file).unwrap()) & 0o777,
            0o600
        );
        assert_eq!(Store::load(file).get(), (settings, None));
    }

    #[test]
    fn a_removed_project_takes_its_settings_along() {
        let (tmp, store) = store();
        let mut settings = with_scripts(ProjectScripts {
            setup: Some("make".into()),
            ..Default::default()
        });
        store.set(settings.clone()).unwrap();
        let file = tmp.path().join("hive/settings.json");
        // One without settings writes nothing.
        std::fs::remove_file(&file).unwrap();
        assert_eq!(store.forget("/other"), Ok(None));
        assert!(!file.exists());
        settings.projects.clear();
        assert_eq!(store.forget("/r"), Ok(Some(settings.clone())));
        assert_eq!(store.scripts("/r"), ProjectScripts::default());
        assert_eq!(Store::load(file).get(), (settings, None));
    }

    #[test]
    fn a_bad_keymap_never_refuses_the_file_and_its_problems_go_with_the_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("settings.json");
        std::fs::write(
            &file,
            r#"{"agents":{"silence_secs":9},"keymap":{"comment":3,"palette":"ctrl+shift+k","palete":"Ctrl+J"}}"#,
        )
        .unwrap();
        let (settings, warning) = Store::load(file.clone()).get();
        assert_eq!(warning, None);
        assert_eq!(settings.agents.silence_secs, 9);
        // The valid entry in its one form, the bad ones as written.
        let keymap =
            serde_json::json!({"comment": 3, "palette": "Ctrl+Shift+K", "palete": "Ctrl+J"});
        assert_eq!(settings.keymap.0, keymap);
        assert_eq!(
            message(settings.clone(), &[]),
            Control::Settings {
                settings,
                problems: vec![
                r#"keymap.comment: a shortcut is a text like "Ctrl+Alt+M" or a list of them (got a number)"#.into(),
                r#"keymap: Hive has no command "palete""#.into(),
                ]
            }
        );
        // Even a keymap of the wrong type.
        std::fs::write(&file, r#"{"agents":{"silence_secs":9},"keymap":[1]}"#).unwrap();
        let (settings, warning) = Store::load(file).get();
        assert_eq!((settings.agents.silence_secs, warning), (9, None));
        let problem = "keymap: it is a list holding something other than texts where command ids and their shortcuts were expected";
        assert_eq!(
            message(settings.clone(), &[]),
            Control::Settings {
                settings,
                problems: vec![problem.into()]
            }
        );
        assert_eq!(
            message(Settings::default(), &[]),
            Control::Settings {
                settings: Settings::default(),
                problems: Vec::new()
            }
        );
    }

    #[test]
    fn a_bad_alert_rule_costs_no_other_setting_and_stays_as_written() {
        let (tmp, store) = store();
        let file = tmp.path().join("hive/settings.json");
        let written = serde_json::json!([
            {"name": "Bad", "when": "file", "pattern": "../SECRET"},
            {"name": "Good", "when": "file", "pattern": "~/.ssh/"},
        ]);
        let text = serde_json::json!({"agents": {"silence_secs": 9, "alert_rules": written},
            "keymap": {"palete": "Ctrl+J"}});
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text.to_string()).unwrap();
        drop(store);
        let store = Store::load(file.clone());
        let (settings, warning) = store.get();
        assert_eq!((settings.agents.silence_secs, warning), (9, None));
        // The keymap's problems, then the rules'.
        assert_eq!(
            message(settings.clone(), &[]),
            Control::Settings {
                settings: settings.clone(),
                problems: vec![
                    r#"keymap: Hive has no command "palete""#.into(),
                    "agents.alert_rules[0]: `pattern` must not hold `..`".into(),
                ]
            }
        );
        let names = |store: &Store| -> Vec<String> {
            let rules = store.alert_rules().into_iter();
            rules.map(|rule| rule.name).collect()
        };
        assert_eq!(names(&store), ["Good"]);
        // Saving another setting keeps it.
        let mut next = settings.clone();
        next.agents.silence_secs = 10;
        store.set(next.clone()).unwrap();
        assert_eq!(
            Store::load(file.clone()).get().0.agents.alert_rules.0,
            written
        );
        // One more that is wrong is refused, and nothing changes.
        let rules = next.agents.alert_rules.0.as_array_mut().unwrap();
        rules.push(serde_json::json!({"name": "More", "when": "command"}));
        let refused = store.set(next.clone()).unwrap_err();
        assert_eq!(refused.to_string(), "The alert rule needs a `text`");
        assert_eq!(names(&store), ["Good"]);
        next.agents.alert_rules.0[2]["text"] = "make".into();
        store.set(next).unwrap();
        assert_eq!(names(&store), ["Good", "More"]);
    }

    #[test]
    fn a_saved_keymap_keeps_a_bad_entry_as_written_and_the_rest_normalised() {
        let (tmp, store) = store();
        let settings = Settings {
            keymap: keymap::Keymap(serde_json::json!({
                "comment": ["Hyper+M"],
                "palette": ["alt+shift+k", "Alt+Shift+K"],
            })),
            ..Settings::default()
        };
        let saved = store.set(settings).unwrap();
        let keymap = serde_json::json!({"comment": ["Hyper+M"], "palette": "Alt+Shift+K"});
        assert_eq!(saved.keymap.0, keymap);
        let file = tmp.path().join("hive/settings.json");
        assert_eq!(Store::load(file).get().0.keymap.0, keymap);
    }

    #[test]
    fn a_plugin_in_use_has_its_commands_known_to_the_keymap() {
        let (_tmp, store) = store();
        let keymap = serde_json::json!({"docker.restart": "ctrl+alt+r"});
        let settings = Settings {
            keymap: keymap::Keymap(keymap.clone()),
            ..Settings::default()
        };
        // No plugin read yet: an unknown command, kept as written.
        let saved = store.set(settings.clone()).unwrap();
        assert_eq!(saved.keymap.0, keymap);
        let unknown = r#"keymap: Hive has no command "docker.restart""#.to_owned();
        let sent = Control::Settings {
            settings: saved.clone(),
            problems: vec![unknown],
        };
        assert_eq!(store.message(saved), sent);
        // Read: known, normalised on the next save; told only when they change.
        let commands = vec!["docker.restart".to_owned()];
        assert!(store.set_plugin_commands(commands.clone()));
        assert!(!store.set_plugin_commands(commands));
        let saved = store.set(settings).unwrap();
        assert_eq!(
            saved.keymap.0,
            serde_json::json!({"docker.restart": "Ctrl+Alt+R"})
        );
        let sent = Control::Settings {
            settings: saved.clone(),
            problems: Vec::new(),
        };
        assert_eq!(store.message(saved), sent);
        assert!(store.set_plugin_commands(Vec::new()));
    }

    #[test]
    fn a_partial_file_keeps_the_defaults_for_the_rest() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("settings.json");
        std::fs::write(
            &file,
            r#"{"notifications":{"volume":0},"appearance":{"diff_colors":"color-blind"},"other":true}"#,
        )
        .unwrap();
        let mut expected = Settings::default();
        expected.notifications.volume = 0;
        // The theme stays its default beside the diff's colours (28.6).
        expected.appearance.diff_colors = hive_protocol::DiffColors::ColorBlind;
        assert_eq!(Store::load(file.clone()).get(), (expected, None));
        // A project allowed for the chats Hive once had (7.3) keeps its other settings.
        let old = r#"{"projects":{"/r":{"scripts":{"setup":"make"},"chat_confirmed":true}}}"#;
        std::fs::write(&file, old).unwrap();
        let setup = ProjectScripts {
            setup: Some("make".into()),
            ..Default::default()
        };
        assert_eq!(Store::load(file).get(), (with_scripts(setup), None));
    }

    #[test]
    fn an_old_default_font_becomes_the_themes_and_a_chosen_one_stays() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("settings.json");
        let read = |terminal: &str| {
            std::fs::write(&file, format!(r#"{{"terminal":{terminal}}}"#)).unwrap();
            let terminal = Store::load(file.clone()).get().0.terminal;
            (terminal.font_family, terminal.font_size)
        };
        let old = r#"{"font_family":"\"IBM Plex Mono\", monospace","font_size":15}"#;
        assert_eq!(read(old), (None, Some(15)));
        let before_themes =
            r#"{"font_family":"\"Hive Mono\", \"Symbols Nerd Font\", monospace","font_size":13}"#;
        assert_eq!(read(before_themes), (None, None));
        assert_eq!(
            read(r#"{"font_family":"\"IBM Plex Mono\"","font_size":12}"#),
            (Some("\"IBM Plex Mono\"".into()), Some(12))
        );
        assert_eq!(read(r#"{"font_family":null}"#), (None, None));
        // The file is only read: loaded again, the same.
        assert_eq!(read(before_themes), (None, None));
    }

    #[test]
    fn a_font_chosen_since_themes_stays_across_restarts_even_an_old_default() {
        for old in OLD_FONT_DEFAULTS {
            let tmp = tempfile::tempdir().unwrap();
            let file = tmp.path().join("settings.json");
            // A file saved before themes, migrated by the first start since.
            let before = serde_json::json!({ "terminal": { "font_family": old, "font_size": 13 } });
            std::fs::write(&file, before.to_string()).unwrap();
            let store = Store::load(file.clone());
            let mut settings = store.get().0;
            let font = |s: &Settings| (s.terminal.font_family.clone(), s.terminal.font_size);
            assert_eq!(font(&settings), (None, None));
            store.set(settings.clone()).unwrap();
            assert_eq!(font(&Store::load(file.clone()).get().0), (None, None));
            // The user then asks for that very family and size.
            settings.terminal.font_family = Some(old.into());
            settings.terminal.font_size = Some(13);
            store.set(settings).unwrap();
            let chosen = (Some(old.to_owned()), Some(13));
            assert_eq!(font(&Store::load(file).get().0), chosen);
        }
    }

    #[test]
    fn a_font_added_to_a_new_installs_file_stays() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("settings.json");
        assert!(write_new_install(&file).unwrap());
        let mut value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        value["terminal"] = serde_json::json!({ "font_family": OLD_FONT_DEFAULTS[1] });
        std::fs::write(&file, value.to_string()).unwrap();
        let family = Store::load(file).get().0.terminal.font_family;
        assert_eq!(family.as_deref(), Some(OLD_FONT_DEFAULTS[1]));
    }

    #[test]
    fn an_invalid_file_is_the_defaults_with_a_warning_and_is_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("settings.json");
        for (contents, why) in [
            ("{", "EOF while parsing"),
            (
                r#"{"terminal":{"font_size":99}}"#,
                "terminal.font_size must be between 8 and 32 (got 99)",
            ),
            (
                r#"{"terminal":{"shell":"zsh"}}"#,
                "unknown variant `zsh`, expected one of `default`, `cmd`, `git_bash`",
            ),
            (
                r#"{"appearance":{"theme":"Dusk"}}"#,
                "appearance.theme must be a theme's id",
            ),
            (
                r#"{"appearance":{"diff_colors":"red-green"}}"#,
                "unknown variant `red-green`, expected `standard` or `color-blind`",
            ),
            (
                &" ".repeat(FILE_LIMIT as usize + 1),
                "input larger than 262144 bytes",
            ),
        ] {
            std::fs::write(&file, contents).unwrap();
            let store = Store::load(file.clone());
            let (settings, warning) = store.get();
            assert_eq!(settings, Settings::default());
            let warning = warning.unwrap();
            assert!(warning.starts_with("Ignoring "), "{warning}");
            assert!(warning.contains(why), "{warning}");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), contents);
            // Saving replaces the file and ends the warning.
            store.set(Settings::default()).unwrap();
            assert_eq!(store.get().1, None);
        }
    }

    #[test]
    fn ensuring_the_file_writes_it_only_when_missing() {
        let (tmp, store) = store();
        let file = tmp.path().join("hive/settings.json");
        assert_eq!(store.file(), file);
        assert_eq!(store.ensure_file().unwrap(), file);
        assert_eq!(Store::load(file.clone()).get(), (Settings::default(), None));
        std::fs::write(&file, "{").unwrap();
        assert_eq!(store.ensure_file().unwrap(), file);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{");
        // No directory for it: the error is returned.
        let blocked = tempfile::tempdir().unwrap();
        std::fs::write(blocked.path().join("hive"), "").unwrap();
        let store = Store::load(blocked.path().join("hive/settings.json"));
        assert!(store.ensure_file().is_err());
    }

    #[test]
    fn a_projects_trust_is_kept_with_its_other_settings() {
        let (tmp, store) = store();
        let scripts = ProjectScripts {
            setup: Some("make".into()),
            ..Default::default()
        };
        store.set(with_scripts(scripts.clone())).unwrap();
        let settings = store.trust("/r", Some("rust"), &[], true).unwrap();
        assert_eq!(settings.projects["/r"].code, None);
        assert_eq!(settings.projects["/r"].answer("rust"), Some(true));
        assert_eq!(settings.projects["/r"].answer("go"), None);
        assert_eq!(settings.projects["/r"].scripts, scripts);
        let settings = store.trust("/other", None, &[], false).unwrap();
        assert_eq!(settings.projects["/other"].code, Some(false));
        let file = tmp.path().join("hive/settings.json");
        assert_eq!(Store::load(file).get().0, settings);
    }

    #[test]
    fn a_projects_refusal_of_every_language_is_lifted_for_the_one_allowed() {
        let (_tmp, store) = store();
        let others = ["rust".to_owned(), "go".to_owned()];
        store.trust("/r", Some("python"), &others, true).unwrap();
        // One more refused under it, which is kept.
        store.trust("/r", None, &others, false).unwrap();
        let settings = store.trust("/r", Some("go"), &others, false).unwrap();
        assert_eq!(settings.projects["/r"].code, Some(false));
        let project = &store
            .trust("/r", Some("rust"), &others, true)
            .unwrap()
            .projects["/r"];
        assert_eq!(project.code, None);
        let answers = ["rust", "go", "python", "vue"].map(|language| project.answer(language));
        assert_eq!(answers, [Some(true), Some(false), Some(false), None]);
        // Taken back as a whole: each language is asked about again, but for what was refused by
        // name and what a newer Hive wrote.
        store.trust("/r", None, &others, false).unwrap();
        let newer = serde_json::json!({"until": 3});
        {
            let mut current = store.current();
            let refused = current.0.projects.get_mut("/r").unwrap();
            (refused.code_languages).insert("vue".into(), newer.clone());
        }
        let project = &store.trust("/r", None, &others, true).unwrap().projects["/r"];
        assert_eq!(project.code, None);
        let answers = ["rust", "go", "python"].map(|language| project.answer(language));
        assert_eq!(answers, [None, Some(false), Some(false)]);
        assert_eq!(project.code_languages["vue"], newer);
    }

    #[test]
    fn an_old_allowed_for_every_language_stays_until_one_is_refused_and_then_goes() {
        let (tmp, store) = store();
        let file = tmp.path().join("hive/settings.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        // Also what a newer Hive may write for a language.
        let newer = r#"{"projects":{"/r":{"code":true,"code_languages":{"go":{"until":3}}}}}"#;
        std::fs::write(&file, newer).unwrap();
        drop(store);
        let store = Store::load(file.clone());
        assert_eq!(store.get().1, None);
        store.trust("/r", Some("rust"), &[], true).unwrap();
        store.trust("/r", None, &[], true).unwrap();
        let written = || -> serde_json::Value {
            let written = std::fs::read(&file).unwrap();
            let mut written: serde_json::Value = serde_json::from_slice(&written).unwrap();
            written["projects"]["/r"].take()
        };
        let project = written();
        assert_eq!(project["code"], true);
        let languages = serde_json::json!({"go": {"until": 3}, "rust": true});
        assert_eq!(project["code_languages"], languages);
        // An older Hive would start what is refused if the "allowed" stayed: it stands by name
        // for what it was about alone.
        let others = ["go".to_owned(), "python".to_owned(), "rust".to_owned()];
        store.trust("/r", Some("vue"), &others, false).unwrap();
        let project = written();
        assert_eq!(project["code"], serde_json::Value::Null);
        let languages = serde_json::json!(
            {"go": {"until": 3}, "python": "before", "rust": true, "vue": false}
        );
        assert_eq!(project["code_languages"], languages);
        // Refused as a whole and lifted: nothing that allowed is left.
        store.trust("/r", None, &others, false).unwrap();
        store.trust("/r", None, &others, true).unwrap();
        let languages = serde_json::json!({"go": {"until": 3}, "vue": false});
        assert_eq!(written()["code_languages"], languages);
    }

    #[test]
    fn a_projects_languages_are_ids_and_not_without_end() {
        let (_tmp, store) = store();
        let why = store.trust("/r", Some("a b"), &[], true).unwrap_err();
        assert!(why.starts_with("projects./r.code_languages"), "{why}");
        for n in 0..CODE_LANGUAGES {
            store.current().0.projects.entry("/r".into()).or_default();
            let project = &mut store.current().0;
            let project = project.projects.get_mut("/r").unwrap();
            (project.code_languages).insert(format!("l{n}"), false.into());
        }
        store.trust("/r", Some("l1"), &[], true).unwrap();
        assert_eq!(
            store.trust("/r", Some("more"), &[], true).unwrap_err(),
            "projects./r.code_languages must name at most 256 languages"
        );
    }

    #[test]
    fn a_plugins_own_settings_are_checked_and_kept() {
        use hive_protocol::plugin::PluginSettings;
        use serde_json::json;
        let with = |entries: &[(&str, &[(&str, serde_json::Value)])]| {
            let mut settings = Settings::default();
            for (id, values) in entries {
                let values = values.iter().map(|(k, v)| ((*k).to_owned(), v.clone()));
                let entry = PluginSettings {
                    settings: values.collect(),
                };
                settings.plugins.insert((*id).to_owned(), entry);
            }
            check(&settings)
        };
        let text = "t".repeat(crate::plugins::manifest::TEXT_SETTING_LIMIT);
        let fits = [
            ("on", json!(true)),
            ("size", json!(2.5)),
            ("label", json!(text)),
        ];
        assert_eq!(with(&[("dusk", &fits)]), Ok(()));
        let value = |key: &str| {
            format!(
                "plugins.dusk.settings.{key} must be a setting's id with true, false, a number or a text of at most 256 bytes"
            )
        };
        for (key, bad) in [
            ("label", json!(format!("{text}t"))),
            ("label", json!("a\nb")),
            ("list", json!([1])),
            ("none", serde_json::Value::Null),
            ("map", json!({})),
        ] {
            assert_eq!(with(&[("dusk", &[(key, bad)])]), Err(value(key)));
        }
        assert_eq!(with(&[("dusk", &[("Key", json!(1))])]), Err(value("Key")));
        let id = "plugins.Dusk is not a plugin's id";
        assert_eq!(with(&[("Dusk", &[])]), Err(id.into()));
        let most = crate::plugins::manifest::SETTING_LIMIT;
        let keys: Vec<(String, serde_json::Value)> =
            (0..=most).map(|n| (format!("k{n}"), json!(n))).collect();
        let keys: Vec<(&str, serde_json::Value)> =
            keys.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        assert_eq!(with(&[("dusk", &keys[..most])]), Ok(()));
        let many = format!("plugins.dusk.settings must hold at most {most} settings");
        assert_eq!(with(&[("dusk", &keys)]), Err(many));
        let ids: Vec<String> = (0..=crate::plugins::PLUGIN_LIMIT)
            .map(|n| format!("p{n}"))
            .collect();
        let entries: Vec<(&str, &[(&str, serde_json::Value)])> =
            ids.iter().map(|id| (id.as_str(), &[][..])).collect();
        assert_eq!(with(&entries[..crate::plugins::PLUGIN_LIMIT]), Ok(()));
        let past = "plugins must hold at most 64 plugins";
        assert_eq!(with(&entries), Err(past.into()));
        // Kept in the file under `plugins.<id>.settings`; none at all, no key.
        let mut settings = Settings::default();
        let empty = serde_json::to_value(&settings).unwrap();
        assert!(empty.get("plugins").is_none());
        let entry = PluginSettings {
            settings: [("on".to_owned(), json!(true))].into(),
        };
        settings.plugins.insert("dusk".into(), entry);
        let kept = serde_json::to_value(&settings).unwrap();
        assert_eq!(kept["plugins"], json!({"dusk": {"settings": {"on": true}}}));
        let back: Settings = serde_json::from_value(kept).unwrap();
        assert_eq!(back, settings);
    }

    #[test]
    fn code_intelligence_settings_are_checked() {
        use hive_protocol::{CodeServerSetting, CodeSettings};
        let server = CodeServerSetting {
            language: "zig".into(),
            files: vec!["*.zig".into(), "build.zig.zon".into()],
            program: "zls".into(),
            args: vec!["--stdio".into()],
            ..Default::default()
        };
        let with = |change: &dyn Fn(&mut CodeSettings)| {
            let mut settings = Settings::default();
            settings.code.servers = vec![server.clone()];
            settings.code.off = vec!["rust".into(), "type_script-2".into()];
            settings.code.diagnostics_off = vec!["python".into()];
            change(&mut settings.code);
            check(&settings)
        };
        assert_eq!(with(&|_| {}), Ok(()));
        let refused = [
            (
                &(|c: &mut CodeSettings| c.max_servers = 0) as &dyn Fn(&mut CodeSettings),
                "code.max_servers must be between 1 and 16 (got 0)",
            ),
            (
                &|c| c.max_servers = 17,
                "code.max_servers must be between 1 and 16 (got 17)",
            ),
            (
                &|c| c.memory_mib = 255,
                "code.memory_mib must be between 256 and 65536 (got 255)",
            ),
            (
                &|c| c.memory_mib = 65_537,
                "code.memory_mib must be between 256 and 65536 (got 65537)",
            ),
            (
                &|c| c.idle_minutes = 0,
                "code.idle_minutes must be between 1 and 1440 (got 0)",
            ),
            (
                &|c| c.idle_minutes = 1441,
                "code.idle_minutes must be between 1 and 1440 (got 1441)",
            ),
            (
                &|c| c.off = vec!["a".into(); 65],
                "code.off must name at most 64 languages",
            ),
            (
                &|c| c.off = vec!["a b".into()],
                "code.off: \"a b\" is not a language id (letters, digits, - and _)",
            ),
            (
                &|c| c.off = vec![String::new()],
                "code.off: \"\" is not a language id (letters, digits, - and _)",
            ),
            (
                &|c| c.off = vec!["x".repeat(65)],
                &format!(
                    "code.off: {:?} is not a language id (letters, digits, - and _)",
                    "x".repeat(65)
                ),
            ),
            (
                &|c| c.off = vec!["x".repeat(81)],
                &format!(
                    "code.off: \"{}…\" is not a language id (letters, digits, - and _)",
                    "x".repeat(80)
                ),
            ),
            (
                &|c| c.diagnostics_off = vec!["a".into(); 65],
                "code.diagnostics_off must name at most 64 languages",
            ),
            (
                &|c| c.diagnostics_off = vec!["a.b".into()],
                "code.diagnostics_off: \"a.b\" is not a language id (letters, digits, - and _)",
            ),
            (
                &|c| c.servers = vec![c.servers[0].clone(); 33],
                "code.servers must hold at most 32 servers",
            ),
            (
                &|c| c.servers[0].language = "é".into(),
                "code.servers.language: \"é\" is not a language id (letters, digits, - and _)",
            ),
            (
                &|c| c.servers[0].files.clear(),
                "code.servers.files must hold 1 to 32 patterns",
            ),
            (
                &|c| c.servers[0].files = vec!["*.a".into(); 33],
                "code.servers.files must hold 1 to 32 patterns",
            ),
            (
                &|c| c.servers[0].files = vec![" ".into()],
                "code.servers.files must not be empty",
            ),
            (
                &|c| c.servers[0].files = vec!["a/b".into()],
                "code.servers.files: \"a/b\" is not *.ext or a file name",
            ),
            (
                &|c| c.servers[0].files = vec!["*".into()],
                "code.servers.files: \"*\" is not *.ext or a file name",
            ),
            (
                &|c| c.servers[0].program = " ".into(),
                "code.servers.program must not be empty",
            ),
            (
                &|c| c.servers[0].program = "x".repeat(4097),
                "code.servers.program must be at most 4096 bytes",
            ),
            (
                &|c| c.servers[0].program = "a\nb".into(),
                "code.servers.program must not hold control characters",
            ),
            (
                &|c| c.servers[0].args = vec![String::new(); 65],
                "code.servers.args must hold at most 64 arguments",
            ),
            (
                &|c| c.servers[0].args = vec!["a\u{0}".into()],
                "code.servers.args: \"a\\0\" is too long or holds control characters",
            ),
            (
                &|c| c.servers[0].args = vec!["x".repeat(4097)],
                // Quoted clipped: a value of any size gives a short line.
                &format!(
                    "code.servers.args: \"{}…\" is too long or holds control characters",
                    "x".repeat(80)
                ),
            ),
        ];
        for (change, why) in refused {
            assert_eq!(with(change), Err(why.to_owned()), "{why}");
        }
        // At their limits.
        let at = with(&|c| {
            c.max_servers = 16;
            c.memory_mib = 65_536;
            c.idle_minutes = 1440;
            c.off = vec!["x".repeat(64); 64];
            c.diagnostics_off = vec!["x".repeat(64); 64];
            c.servers = vec![c.servers[0].clone(); 32];
            c.servers[0].files = vec!["*.a".into(); 32];
            c.servers[0].program = "x".repeat(4096);
            c.servers[0].args = vec!["x".repeat(4096); 64];
        });
        assert_eq!(at, Ok(()));
    }

    #[test]
    fn theme_settings_are_ids_or_refused() {
        let (_tmp, store) = store();
        type Field = fn(&mut Settings) -> &mut String;
        let fields: [(&str, Field); 3] = [
            ("appearance.theme", |s| &mut s.appearance.theme),
            ("appearance.dark_theme", |s| &mut s.appearance.dark_theme),
            ("appearance.light_theme", |s| &mut s.appearance.light_theme),
        ];
        for (name, field) in fields {
            for good in ["system", "dusk", "0.a_b-c", &"a".repeat(theme::NAME_LIMIT)] {
                let mut settings = Settings::default();
                *field(&mut settings) = good.into();
                assert!(store.set(settings).is_ok(), "{name} {good}");
            }
            for bad in [
                "",
                "Dusk",
                "-dusk",
                "a/b",
                &"a".repeat(theme::NAME_LIMIT + 1),
            ] {
                let mut settings = Settings::default();
                *field(&mut settings) = bad.into();
                let refused = store.set(settings).unwrap_err();
                assert!(
                    refused.starts_with(&format!("{name} must be a theme's id: ")),
                    "{refused}"
                );
                assert!(!refused.contains(bad) || bad.is_empty(), "never echoed");
            }
        }
    }

    #[test]
    fn out_of_range_settings_are_refused_and_nothing_changes() {
        let (tmp, store) = store();
        let mut settings = Settings::default();
        settings.notifications.volume = 101;
        assert_eq!(
            store.set(settings),
            Err("notifications.volume must be between 0 and 100 (got 101)".into())
        );
        assert_eq!(store.get(), (Settings::default(), None));
        assert!(!tmp.path().join("hive").exists());
    }

    #[test]
    fn settings_too_large_for_the_file_are_refused() {
        let (_tmp, store) = store();
        let mut settings = Settings::default();
        for i in 0..2000 {
            let path = format!("/{i:0>200}");
            settings.projects.insert(path, ProjectSettings::default());
        }
        let err = store.set(settings).unwrap_err();
        assert!(
            err.ends_with("the settings are larger than 262144 bytes"),
            "{err}"
        );
        assert_eq!(store.get().0, Settings::default());
    }

    #[test]
    fn settings_exactly_as_large_as_the_file_limit_are_saved() {
        let (_tmp, store) = store();
        let sized = |key: String| {
            let mut settings = Settings::default();
            settings.projects.insert(key, ProjectSettings::default());
            settings
        };
        let base = serde_json::to_vec_pretty(&sized("/".into())).unwrap().len();
        let key = format!("/{}", "a".repeat(FILE_LIMIT as usize - base));
        let settings = sized(key);
        assert_eq!(
            serde_json::to_vec_pretty(&settings).unwrap().len() as u64,
            FILE_LIMIT
        );
        assert_eq!(store.set(settings.clone()), Ok(settings));
    }

    #[test]
    fn a_failed_write_is_reported_and_nothing_changes() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("hive"), "").unwrap();
        let store = Store::load(tmp.path().join("hive/settings.json"));
        let mut settings = Settings::default();
        settings.agents.confirm_close = false;
        let err = store.set(settings).unwrap_err();
        assert!(err.starts_with("Cannot save "), "{err}");
        assert_eq!(store.get().0, Settings::default());
    }

    #[test]
    fn every_range_holds_at_its_ends_only() {
        type Field = fn(&mut Settings) -> &mut u32;
        let fields: [(Field, u32, u32); 8] = [
            (|s| s.terminal.font_size.insert(0), 8, 32),
            (|s| &mut s.terminal.scrollback, 1000, 100_000),
            (|s| &mut s.notifications.volume, 0, 100),
            (|s| &mut s.notifications.command_secs, 0, 3600),
            (|s| &mut s.notifications.away_minutes, 0, 240),
            (|s| &mut s.agents.silence_secs, 2, 60),
            (|s| &mut s.agents.long_command_mins, 5, 240),
            (|s| &mut s.remote.keep_minutes, 1, 10_080),
        ];
        for (field, min, max) in fields {
            let mut settings = Settings::default();
            for (value, ok) in [(min, true), (max, true), (max + 1, false)] {
                *field(&mut settings) = value;
                assert_eq!(check(&settings).is_ok(), ok, "{value}");
            }
            if min > 0 {
                *field(&mut settings) = min - 1;
                assert!(check(&settings).is_err(), "{min}");
            }
        }
    }

    #[test]
    fn hosts_are_valid_aliases_each_once_and_at_most_the_limit() {
        let with = |hosts: &[&str]| {
            let mut settings = Settings::default();
            settings.remote.hosts = hosts.iter().map(|h| (*h).to_owned()).collect();
            check(&settings)
        };
        assert_eq!(with(&["gpu-box", "user@lab.example"]), Ok(()));
        assert_eq!(
            with(&["gpu-box", "gpu-box"]),
            Err("The host gpu-box is there twice".into())
        );
        assert_eq!(
            with(&["-oProxyCommand=x"]),
            Err("The host alias \"-oProxyCommand=x\" must not start with -".into())
        );
        let many: Vec<String> = (0..=HOST_LIMIT).map(|i| format!("h{i}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(with(&many[..HOST_LIMIT]), Ok(()));
        assert_eq!(with(&many), Err("At most 32 hosts can be added".into()));
    }

    #[test]
    fn a_joined_hive_has_a_valid_alias_and_owner_and_a_name_of_its_own() {
        let join = |alias: &str, owner: &str| hive_protocol::JoinedHost {
            alias: alias.into(),
            owner: owner.into(),
        };
        let with = |hosts: &[&str], joined: Vec<hive_protocol::JoinedHost>| {
            let mut settings = Settings::default();
            settings.remote.hosts = hosts.iter().map(|h| (*h).to_owned()).collect();
            settings.remote.joined = joined;
            check(&settings)
        };
        // The same alias as one's own host, and two owners there.
        let both = vec![join("gpu-box", "alice"), join("gpu-box", "bob")];
        assert_eq!(with(&["gpu-box"], both), Ok(()));
        assert_eq!(
            with(&[], vec![join("-oX", "alice")]),
            Err("The host alias \"-oX\" must not start with -".into())
        );
        assert_eq!(
            with(&[], vec![join("gpu-box", "Alice;x")]),
            Err(check_login("Alice;x").unwrap_err())
        );
        assert_eq!(
            with(
                &[],
                vec![join("gpu-box", "alice"), join("gpu-box", "alice")]
            ),
            Err("The host alice@gpu-box is there twice".into())
        );
        // One's own alias `alice@gpu-box` and alice's Hive on `gpu-box` would share a name.
        assert_eq!(
            with(&["alice@gpu-box"], vec![join("gpu-box", "alice")]),
            Err("The host alice@gpu-box is there twice".into())
        );
        // The limit counts both.
        let own: Vec<String> = (0..HOST_LIMIT).map(|i| format!("h{i}")).collect();
        let own: Vec<&str> = own.iter().map(String::as_str).collect();
        assert_eq!(
            with(&own, vec![join("gpu-box", "alice")]),
            Err("At most 32 hosts can be added".into())
        );
    }

    #[test]
    fn texts_must_be_short_printable_and_not_blank() {
        let font = |family: &str| {
            let mut settings = Settings::default();
            settings.terminal.font_family = Some(family.into());
            check(&settings)
        };
        assert_eq!(font(&"a".repeat(TEXT_LIMIT)), Ok(()));
        assert_eq!(
            font(&"a".repeat(TEXT_LIMIT + 1)),
            Err("terminal.font_family must be at most 256 characters".into())
        );
        assert_eq!(
            font(" "),
            Err("terminal.font_family must not be empty".into())
        );
        assert_eq!(
            font("a\nb"),
            Err("terminal.font_family must not hold control characters".into())
        );
        let mut settings = Settings::default();
        settings.worktrees.default_base = Some(String::new());
        assert_eq!(
            check(&settings),
            Err("worktrees.default_base must not be empty".into())
        );
    }

    fn with_scripts(scripts: ProjectScripts) -> Settings {
        let mut settings = Settings::default();
        let project = ProjectSettings {
            scripts,
            ..Default::default()
        };
        settings.projects.insert("/r".into(), project);
        settings
    }

    #[test]
    fn scripts_are_checked_and_read_by_project() {
        let run = |name: &str, command: &str| hive_protocol::RunScript {
            name: name.into(),
            command: command.into(),
        };
        let scripts = ProjectScripts {
            setup: Some("bun install\n\tmake".into()),
            run: vec![run("dev", "bun dev")],
            archive: Some("a".repeat(SCRIPT_LIMIT)),
        };
        let (_tmp, store) = store();
        store.set(with_scripts(scripts.clone())).unwrap();
        assert_eq!(store.scripts("/r"), scripts);
        assert_eq!(store.scripts("/other"), ProjectScripts::default());
        let refused = |scripts: ProjectScripts| check(&with_scripts(scripts)).unwrap_err();
        let setup = |text: &str| ProjectScripts {
            setup: Some(text.into()),
            ..Default::default()
        };
        assert_eq!(
            refused(setup(" \n")),
            "projects./r.scripts.setup must not be empty"
        );
        assert_eq!(
            refused(setup("a\u{1b}[2J")),
            "projects./r.scripts.setup must not hold control characters"
        );
        assert_eq!(
            refused(ProjectScripts {
                archive: Some("a".repeat(SCRIPT_LIMIT + 1)),
                ..Default::default()
            }),
            "projects./r.scripts.archive must be at most 16384 bytes"
        );
        let runs = |r| ProjectScripts {
            run: vec![r],
            ..Default::default()
        };
        assert_eq!(
            refused(runs(run("a\nb", "x"))),
            "projects./r.scripts.run.name must not hold control characters"
        );
        assert_eq!(
            refused(runs(run("dev", ""))),
            "projects./r.scripts.run.command must not be empty"
        );
        let twice = ProjectScripts {
            run: vec![run("dev", "a"), run("test", "b"), run("dev", "c")],
            ..Default::default()
        };
        assert_eq!(
            refused(twice),
            "projects./r.scripts.run.name \"dev\" is used twice"
        );
    }

    fn account(name: &str, dir: &str) -> Account {
        Account {
            name: name.into(),
            config_dir: dir.into(),
            hive_folder: false,
        }
    }

    #[test]
    fn an_account_folder_with_a_trailing_separator_is_kept_without_it() {
        let (tmp, store) = store();
        let work = tmp.path().join("work").display().to_string();
        std::fs::create_dir(&work).unwrap();
        let clicked = format!("{work}{}", std::path::MAIN_SEPARATOR);
        let mut settings = Settings::default();
        settings.claude.accounts.push(account("Work", &clicked));
        let saved = store.set(settings).unwrap();
        assert_eq!(saved.claude.accounts[0].config_dir, work);
        // A file written before (22.2) reads the same way.
        let file = tmp.path().join("old.json");
        let mut old = saved.clone();
        old.claude.accounts[0].config_dir = clicked;
        std::fs::write(&file, serde_json::to_vec(&old).unwrap()).unwrap();
        assert_eq!(read(&file).unwrap().0, saved);
    }

    #[test]
    fn accounts_are_saved_read_back_and_chosen_for_new_terminals() {
        let (tmp, store) = store();
        let work = tmp.path().join("work").display().to_string();
        std::fs::create_dir(&work).unwrap();
        let mut settings = Settings::default();
        settings.claude.accounts.push(account("Work", &work));
        assert_eq!(store.set(settings.clone()), Ok(settings.clone()));
        assert_eq!(store.account_dirs(), std::slice::from_ref(&work));
        let file = tmp.path().join("hive/settings.json");
        assert_eq!(Store::load(file.clone()).get(), (settings.clone(), None));
        // A terminal gets its space's account (22.5), the default one for a folder no account
        // has, or the one asked for when it is an account.
        let asked = |dir: Option<&str>| {
            let config_dir = dir.map(Into::into);
            store.claude_dir(Some(AccountDir { config_dir }), Some(work.clone()))
        };
        assert_eq!(
            store.claude_dir(None, Some(work.clone())),
            Ok(Some(work.clone()))
        );
        assert_eq!(store.claude_dir(None, Some("/other".into())), Ok(None));
        assert_eq!(store.claude_dir(None, None), Ok(None));
        assert_eq!(store.known(Some(work.clone())), Some(work.clone()));
        assert_eq!(asked(None), Ok(None));
        assert_eq!(asked(Some(&work)), Ok(Some(work.clone())));
        assert_eq!(
            asked(Some("/other")),
            Err("No Claude account has the folder /other".into())
        );
        // Each terminal's account is shown by name (21.7).
        assert_eq!(store.account_name(Some(&work)), "Work");
        assert_eq!(store.account_name(None), DEFAULT_ACCOUNT);
        assert_eq!(store.account_name(Some("/other")), DEFAULT_ACCOUNT);

        // A known folder may be gone since; a new one must exist.
        std::fs::remove_dir_all(&work).unwrap();
        settings.agents.silence_secs = 9;
        assert_eq!(store.set(settings.clone()), Ok(settings.clone()));
        let missing = tmp.path().join("new").display().to_string();
        let mut added = settings.clone();
        added.claude.accounts.push(account("New", &missing));
        assert_eq!(
            store.set(added),
            Err(format!(
                "The Claude config folder: {missing} is not a folder"
            ))
        );
        // An account a space uses cannot be removed (22.5), naming the space; nothing changes.
        let mut removed = settings.clone();
        removed.claude.accounts.clear();
        let used = |dir: &str| (dir == work).then(|| "Work".to_owned());
        assert_eq!(
            store.set_with(removed.clone(), &used, &|_| None),
            Err(
                "Work is the Claude account of the space Work: choose another one for it first"
                    .into()
            )
        );
        assert_eq!(store.get().0, settings);
        // Kept, or used by no space: saved.
        assert_eq!(
            store.set_with(settings.clone(), &used, &|_| None),
            Ok(settings)
        );
        assert_eq!(
            store.set_with(removed.clone(), &|_| None, &|_| None),
            Ok(removed)
        );
        assert_eq!(store.account_dirs(), Vec::<String>::new());
    }

    #[test]
    fn the_account_selected_before_spaces_had_one_goes_to_them_and_leaves_the_file() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("settings.json");
        // An absolute folder on this platform (`/w` is not one on Windows).
        let w = if cfg!(windows) { r"C:\w" } else { "/w" };
        let accounts = serde_json::json!([{"name": "Work", "config_dir": w}]);
        let old = serde_json::json!({"claude": {"accounts": accounts, "account": w}}).to_string();
        let old = old.as_str();
        std::fs::write(&file, old).unwrap();
        // The old file still loads, as before.
        let store = Store::load(file.clone());
        let mut expected = Settings::default();
        expected.claude.accounts.push(account("Work", w));
        assert_eq!(store.get(), (expected.clone(), None));
        // The spaces refuse it: the file is kept, and the next start tries again.
        let given = std::cell::RefCell::new(Vec::new());
        let mut refuse = |dir: &str| {
            given.borrow_mut().push(dir.to_owned());
            Err("no".to_owned())
        };
        store.migrate_account(&mut refuse);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), old);
        let mut take = |dir: &str| {
            given.borrow_mut().push(dir.to_owned());
            Ok(())
        };
        store.migrate_account(&mut take);
        assert_eq!(*given.borrow(), [w, w]);
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(!saved.contains("\"account\""), "{saved}");
        assert_eq!(Store::load(file.clone()).get(), (expected, None));
        // Once only.
        store.migrate_account(&mut take);
        assert_eq!(given.borrow().len(), 2);
        // The default account, or a folder no account has, is no space's: only the file changes.
        for old in [
            r#"{"claude":{"account":null}}"#,
            r#"{"claude":{"account":"/gone"}}"#,
        ] {
            std::fs::write(&file, old).unwrap();
            let store = Store::load(file.clone());
            assert_eq!(store.get(), (Settings::default(), None));
            store.migrate_account(&mut take);
            assert_eq!(given.borrow().len(), 2, "{old}");
            let saved = std::fs::read_to_string(&file).unwrap();
            assert!(!saved.contains("\"account\""), "{saved}");
        }
        // A file without it is not written.
        std::fs::write(&file, "{}").unwrap();
        Store::load(file.clone()).migrate_account(&mut take);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}");
    }

    // `/x` is no absolute path on Windows.
    #[cfg(unix)]
    #[test]
    fn old_files_with_a_trailing_separator_still_give_a_space_its_account() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("settings.json");
        let accounts = serde_json::json!([{"name": "Work", "config_dir": "/x/"}]);
        let old = serde_json::json!({"claude": {"accounts": accounts}});
        std::fs::write(&file, old.to_string()).unwrap();
        let store = Store::load(file);
        // An old `spaces.json` as read (`projects.rs`): parsed, then checked.
        let env = r#"{"git_name":null,"git_email":null,"gh_config_dir":null,"gh_account":null,"claude_account":"/x/"}"#;
        let json = format!(
            r#"{{"current":"w","spaces":[{{"id":"w","name":"W","projects":[],"groups":[],"env":{env}}}]}}"#
        );
        let spaces = serde_json::from_str::<spaces::Spaces>(&json)
            .unwrap()
            .check()
            .unwrap();
        let account = spaces.spaces[0].env.claude_account.clone();
        assert_eq!(account.as_deref(), Some("/x"));
        // Its terminals get the account's folder as `CLAUDE_CONFIG_DIR`.
        assert_eq!(store.claude_dir(None, account), Ok(Some("/x".into())));
        // And the account cannot be removed while the space uses it (22.5).
        let mut removed = store.get().0;
        removed.claude.accounts.clear();
        let using = |dir: &str| spaces.using(dir).map(|s| s.name.clone());
        assert_eq!(
            store.set_with(removed, &using, &|_| None),
            Err(
                "Work is the Claude account of the space W: choose another one for it first".into()
            )
        );
    }

    #[test]
    fn a_selected_account_with_a_trailing_separator_goes_to_the_spaces_without_it() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("settings.json");
        let w = if cfg!(windows) { r"C:\w" } else { "/w" };
        let slash = format!("{w}{}", std::path::MAIN_SEPARATOR);
        // Either side may have it (22.2): the account's folder, the selected one, or both.
        for (folder, selected) in [
            (&slash, w),
            (&w.to_owned(), slash.as_str()),
            (&slash, &slash),
        ] {
            let accounts = serde_json::json!([{"name": "Work", "config_dir": folder}]);
            let old = serde_json::json!({"claude": {"accounts": accounts, "account": selected}});
            std::fs::write(&file, old.to_string()).unwrap();
            let given = std::cell::RefCell::new(Vec::new());
            Store::load(file.clone()).migrate_account(&mut |dir: &str| {
                given.borrow_mut().push(dir.to_owned());
                Ok(())
            });
            assert_eq!(*given.borrow(), [w], "{folder} {selected}");
        }
    }

    // `/a` is no absolute path on Windows.
    #[cfg(unix)]
    #[test]
    fn account_names_and_folders_are_checked() {
        let refused = |accounts: &[Account]| {
            let mut settings = Settings::default();
            settings.claude.accounts = accounts.to_vec();
            check(&settings).unwrap_err()
        };
        let long = "x".repeat(spaces::NAME_LIMIT + 1);
        let cases = [
            (vec![account(" ", "/a")], "Enter a name for the account"),
            (
                vec![account(&long, "/a")],
                "The name is longer than 64 characters",
            ),
            (
                vec![account(" Work", "/a")],
                "The account name \" Work\" has spaces around it",
            ),
            (
                vec![account("W", "a")],
                "The Claude config folder must be an absolute path",
            ),
            (
                vec![account("W", " ")],
                "The Claude config folder of W is blank or has spaces around it",
            ),
            (
                vec![account("W", "/a ")],
                "The Claude config folder of W is blank or has spaces around it",
            ),
            (
                vec![account("Default", "/a")],
                "Another account is named Default",
            ),
            (
                vec![account("W", "/a"), account("W", "/b")],
                "Another account is named W",
            ),
            (
                vec![account("W", "/a"), account("V", "/a")],
                "Another account has the Claude config folder /a",
            ),
        ];
        for (accounts, message) in cases {
            assert_eq!(refused(&accounts), message);
        }
        let mut fine = Settings::default();
        fine.claude.accounts = vec![account("W", "/a"), account("V", "/b")];
        assert_eq!(check(&fine), Ok(()));
        // At most ACCOUNT_LIMIT accounts, counted before anything else is checked.
        let many = |n: usize| (0..n).map(|i| account(&format!("A{i}"), &format!("/{i}")));
        fine.claude.accounts = many(ACCOUNT_LIMIT).collect();
        assert_eq!(check(&fine), Ok(()));
        let mut too_many: Vec<Account> = many(ACCOUNT_LIMIT + 1).collect();
        too_many[0].name = " ".into();
        assert_eq!(refused(&too_many), "At most 64 accounts can be added");
    }

    #[test]
    fn a_terminal_names_the_default_account_by_its_configured_name() {
        let (tmp, store) = store();
        let file = tmp.path().join("hive/settings.json");
        std::fs::create_dir(tmp.path().join("hive")).unwrap();
        // Renamed (21.4): a terminal without an account, or of a folder no account has.
        let mut settings = Settings::default();
        settings.claude.default_name = "Personal".into();
        store.set(settings.clone()).unwrap();
        assert_eq!(store.account_name(None), "Personal");
        assert_eq!(store.account_name(Some("/other")), "Personal");
        // Emptied, or missing from the file: "Default".
        settings.claude.default_name = String::new();
        store.set(settings).unwrap();
        assert_eq!(store.account_name(None), "Default");
        std::fs::write(&file, r#"{"claude":{"accounts":[]}}"#).unwrap();
        assert_eq!(Store::load(file).account_name(None), "Default");
    }

    // `/a` is no absolute path on Windows.
    #[cfg(unix)]
    #[test]
    fn the_default_account_is_renamed_and_no_other_account_takes_its_name() {
        let (tmp, store) = store();
        let file = tmp.path().join("hive/settings.json");
        std::fs::create_dir(tmp.path().join("hive")).unwrap();
        // A file from before 21.4, without the name, and one with it empty: "Default".
        for old in [
            r#"{"claude":{"accounts":[]}}"#,
            r#"{"claude":{"default_name":""}}"#,
        ] {
            std::fs::write(&file, old).unwrap();
            let read = Store::load(file.clone()).get();
            assert_eq!(read.0.claude.default_name, "Default", "{old}");
            assert_eq!(read.1, None);
        }
        // Renamed, saved and read back.
        let mut settings = Settings::default();
        settings.claude.default_name = "Personal".into();
        assert_eq!(store.set(settings.clone()), Ok(settings.clone()));
        let read = Store::load(file.clone()).get().0;
        assert_eq!(read.claude.default_name, "Personal");
        // Emptied, it is "Default" again.
        let mut emptied = settings.clone();
        emptied.claude.default_name = String::new();
        assert_eq!(store.set(emptied).unwrap().claude.default_name, "Default");
        assert_eq!(store.get().0.claude.default_name, "Default");

        // Its current name is taken: "Default" is free once it is renamed.
        let with = |default: &str, names: &[&str]| {
            let mut settings = Settings::default();
            settings.claude.default_name = default.into();
            let dirs = names.iter().enumerate();
            let accounts = dirs.map(|(i, n)| account(n, &format!("/{i}")));
            settings.claude.accounts = accounts.collect();
            check(&settings)
        };
        let taken = |name: &str| Err(format!("Another account is named {name}"));
        assert_eq!(with("Personal", &["Personal"]), taken("Personal"));
        assert_eq!(with("", &["Default"]), taken("Default"));
        assert_eq!(with("Personal", &["Default", "Work"]), Ok(()));
        // Its name follows an account name's rules.
        let long = "x".repeat(spaces::NAME_LIMIT + 1);
        let cases = [
            (" ", "Enter a name for the default account".to_owned()),
            (&long, "The name is longer than 64 characters".to_owned()),
            ("A\u{7}", "The name has control characters".to_owned()),
            (
                " Personal",
                "The default account's name \" Personal\" has spaces around it".to_owned(),
            ),
        ];
        for (name, message) in cases {
            assert_eq!(with(name, &[]), Err(message), "{name:?}");
        }

        // A space's old folder named as the default account gets a number.
        let mut renamed = Settings::default();
        renamed.claude.default_name = "Personal".into();
        store.set(renamed).unwrap();
        let legacy = vec![("Personal".to_owned(), "/p".to_owned())];
        assert_eq!(store.migrate(legacy, vec![]), Ok(()));
        assert_eq!(store.get().0.claude.accounts, [account("Personal 2", "/p")]);
    }

    // `/a` is no absolute path on Windows.
    #[cfg(unix)]
    #[test]
    fn the_spaces_claude_folders_become_accounts_once() {
        let (tmp, store) = store();
        let legacy = |list: &[(&str, &str)]| -> Vec<(String, String)> {
            list.iter()
                .map(|(n, d)| (n.to_string(), d.to_string()))
                .collect()
        };
        // Nothing to make: nothing is written.
        assert_eq!(store.migrate(vec![], vec![]), Ok(()));
        assert!(!tmp.path().join("hive").exists());
        let spaces = [
            ("Work", "/w"),
            ("Default", "/d"),
            // A trailing separator is the same folder (22.2), kept without it.
            ("Also work", "/w/"),
            ("Work", "/x"),
            ("Default", "/y/"),
        ];
        assert_eq!(store.migrate(legacy(&spaces), vec![]), Ok(()));
        let made = [
            account("Work", "/w"),
            account("Default 2", "/d"),
            account("Work 2", "/x"),
            account("Default 3", "/y"),
        ];
        assert_eq!(store.get().0.claude.accounts, made);
        // Idempotent: a folder already an account is not made again.
        assert_eq!(store.migrate(legacy(&spaces), vec![]), Ok(()));
        let file = tmp.path().join("hive/settings.json");
        assert_eq!(Store::load(file.clone()).get().0.claude.accounts, made);
        // A name made too long by its number is refused, and nothing changes.
        let long = "x".repeat(spaces::NAME_LIMIT);
        let err = store.migrate(legacy(&[(&long, "/l"), (&long, "/m")]), vec![]);
        assert_eq!(err, Err("The name is longer than 64 characters".into()));
        assert_eq!(store.get().0.claude.accounts, made);
        // As many names are tried as it takes: one more than the accounts and the default one.
        let fresh = Store::load(tmp.path().join("fresh/settings.json"));
        let numbered = legacy(&[("Default 2", "/a"), ("Default", "/b")]);
        assert_eq!(fresh.migrate(numbered, vec![]), Ok(()));
        let names: Vec<String> = fresh
            .get()
            .0
            .claude
            .accounts
            .into_iter()
            .map(|a| a.name)
            .collect();
        assert_eq!(names, ["Default 2", "Default 3"]);
        // An ignored settings file is not replaced.
        std::fs::write(&file, "{").unwrap();
        let ignored = Store::load(file.clone());
        let err = ignored.migrate(legacy(&[("Z", "/z")]), vec![]).unwrap_err();
        assert!(err.starts_with("Ignoring "), "{err}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{");
    }

    #[test]
    fn gh_config_folders_are_checked_kept_and_not_removed_while_a_space_uses_one() {
        let (tmp, store) = store();
        let dir = tmp.path().join("gh-work");
        std::fs::create_dir(&dir).unwrap();
        let dir = dir.display().to_string();
        let with = |dirs: &[&str]| {
            let mut settings = Settings::default();
            settings.gh.config_dirs = dirs.iter().map(|d| d.to_string()).collect();
            settings
        };
        // Kept without a trailing separator (22.2), read back.
        let saved = store.set(with(&[&format!("{dir}/")])).unwrap();
        assert_eq!(saved, with(&[&dir]));
        let file = tmp.path().join("hive/settings.json");
        assert_eq!(Store::load(file).get().0, saved);
        // A new one must exist, absolute, once.
        let missing = tmp.path().join("missing").display().to_string();
        let refused = [
            (
                with(&[&dir, &missing]),
                format!("The GitHub CLI config folder: {missing} is not a folder"),
            ),
            (
                with(&[&dir, "rel"]),
                "The GitHub CLI config folder must be an absolute path".into(),
            ),
            (
                with(&[&dir, " "]),
                "The gh config folder \" \" is blank or has spaces around it".into(),
            ),
            (
                with(&[&dir, &dir]),
                format!("The gh config folder {dir} is there twice"),
            ),
        ];
        for (settings, message) in refused {
            assert_eq!(store.set(settings), Err(message));
        }
        let many: Vec<String> = (0..=ACCOUNT_LIMIT).map(|i| format!("{dir}{i}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(
            store.set(with(&many)),
            Err("At most 64 gh config folders can be added".into())
        );
        assert!(check(&with(&many[..ACCOUNT_LIMIT])).is_ok());
        // One a space's account is in cannot be removed (24.13), naming the space.
        let used = |d: &str| (d == dir).then(|| "Work".to_owned());
        assert_eq!(
            store.set_with(with(&[]), &|_| None, &used),
            Err(format!(
                "The GitHub account of the space Work is in {dir}: choose another one for it first"
            ))
        );
        assert_eq!(store.get().0, saved);
        assert_eq!(store.set_with(saved.clone(), &|_| None, &used), Ok(saved));
        assert_eq!(
            store.set_with(with(&[]), &|_| None, &|_| None),
            Ok(with(&[]))
        );
    }

    // `/g` is no absolute path on Windows.
    #[cfg(unix)]
    #[test]
    fn the_spaces_gh_folders_join_the_settings_once() {
        let (tmp, _) = store();
        let mut settings = Settings::default();
        settings.gh.config_dirs = vec!["/g".into()];
        let file = tmp.path().join("hive/settings.json");
        save(&file, &settings).unwrap();
        let store = Store::load(file.clone());
        let gh = vec!["/g".to_owned(), "/w".to_owned()];
        assert_eq!(store.migrate(vec![], gh.clone()), Ok(()));
        assert_eq!(store.get().0.gh.config_dirs, gh);
        assert_eq!(Store::load(file).get().0.gh.config_dirs, gh);
        // Already there: nothing changes.
        assert_eq!(store.migrate(vec![], vec!["/w".into()]), Ok(()));
        assert_eq!(store.get().0.gh.config_dirs, gh);
    }

    /// A store in a temporary folder whose account folders go in `accounts/` there.
    #[cfg(unix)]
    fn store_with_accounts() -> (tempfile::TempDir, Store, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let accounts = tmp.path().join("hive/accounts");
        let file = tmp.path().join("hive/settings.json");
        let store = Store::load(file).with_accounts(accounts.clone());
        (tmp, store, accounts)
    }

    #[test]
    fn an_account_folder_is_named_after_the_account() {
        assert_eq!(slug("Work"), "work");
        assert_eq!(slug("  Work 2 -- Client!  "), "work-2-client");
        assert_eq!(slug("Ação"), "ação");
        assert_eq!(slug("../.."), "");
        assert_eq!(slug("/"), "");
        let accounts = Path::new("/h/accounts");
        // Spelled as Hive joins it (with `\` on Windows).
        let made = accounts.join("work-2");
        assert!(own(accounts, made.to_str().unwrap()));
        assert!(!own(accounts, "/h/accounts/Work"));
        assert!(!own(accounts, "/h/accounts/.."));
        assert!(!own(accounts, "/h/accounts/work/inner"));
        assert!(!own(accounts, "/h/accounts"));
        assert!(!own(accounts, "/h/.claude-work"));
        // Only as Hive spells it.
        for alias in [
            "/h/accounts/work/",
            "/h/accounts//work",
            "/h/accounts/./work",
            "/h//accounts/work",
        ] {
            assert!(!own(accounts, alias), "{alias}");
        }
    }

    // Unix: the folder's mode, and absolute folders as `/`.
    #[cfg(unix)]
    #[test]
    fn a_new_account_gets_a_private_folder_of_its_own_and_keeps_it_marked() {
        let (tmp, store, accounts) = store_with_accounts();
        let settings = store.create_account("Work 2").unwrap();
        let dir = accounts.join("work-2");
        let made = Account {
            name: "Work 2".into(),
            config_dir: dir.display().to_string(),
            hive_folder: true,
        };
        assert_eq!(settings.claude.accounts, std::slice::from_ref(&made));
        assert_eq!(store.get().0, settings);
        let mode = |dir: &Path| crate::mode::of(&std::fs::metadata(dir).unwrap()) & 0o777;
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&accounts), 0o700);
        // Read back: marked by the service, whatever the file or the app says.
        let file = tmp.path().join("hive/settings.json");
        let saved = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, saved.replace("true", "false")).unwrap();
        let again = Store::load(file.clone()).with_accounts(accounts.clone());
        assert_eq!(again.get().0.claude.accounts, std::slice::from_ref(&made));
        assert!(!Store::load(file).get().0.claude.accounts[0].hive_folder);
        let mut unmarked = settings.clone();
        unmarked.claude.accounts[0].hive_folder = false;
        assert_eq!(again.set(unmarked), Ok(settings));
    }

    #[cfg(unix)]
    #[test]
    fn a_taken_or_unsafe_account_name_makes_no_folder() {
        let (tmp, store, accounts) = store_with_accounts();
        let before = store.create_account("Work").unwrap();
        // The name is taken, or the folder another account's.
        assert_eq!(
            store.create_account("Work"),
            Err("Another account is named Work".into())
        );
        let dir = accounts.join("work").display().to_string();
        assert_eq!(
            store.create_account("work!"),
            Err(format!(
                "Another account has the Claude config folder {dir}"
            ))
        );
        // A folder there already, though no account has it.
        std::fs::create_dir(accounts.join("home")).unwrap();
        let home = accounts.join("home").display().to_string();
        assert_eq!(
            store.create_account("Home"),
            Err(format!(
                "{home} exists already: give the account another name"
            ))
        );
        // No letter or digit to name a folder after.
        for name in ["../..", "/", "--"] {
            assert_eq!(
                store.create_account(name),
                Err(format!(
                    "{name:?} cannot name a folder: give the account a letter or a digit"
                ))
            );
        }
        assert_eq!(store.get().0, before);
        let mut left: Vec<_> = std::fs::read_dir(&accounts)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        left.sort();
        assert_eq!(left, ["home", "work"]);
        // A folder that cannot be made, or settings that cannot be saved, leave nothing.
        std::fs::write(tmp.path().join("file"), "").unwrap();
        let file = tmp.path().join("hive/b.json");
        let blocked = Store::load(file).with_accounts(tmp.path().join("file/accounts"));
        let err = blocked.create_account("Work").unwrap_err();
        assert!(err.starts_with("Cannot make "), "{err}");
        let file = tmp.path().join("file/settings.json");
        let unsaved = Store::load(file).with_accounts(accounts.clone());
        let err = unsaved.create_account("Other").unwrap_err();
        assert!(err.starts_with("Cannot save "), "{err}");
        assert!(!accounts.join("other").exists());
    }

    #[cfg(unix)]
    #[test]
    fn another_spelling_of_a_hive_folder_never_deletes_it() {
        let (_tmp, store, accounts) = store_with_accounts();
        store.create_account("Work").unwrap();
        let work = accounts.join("work");
        std::fs::write(work.join(".claude.json"), "{}").unwrap();
        let work = work.display().to_string();
        // A trailing separator is the same spelling (22.2): that folder is taken.
        let mut settings = store.get().0;
        settings
            .claude
            .accounts
            .push(account("Slash", &format!("{work}/")));
        assert_eq!(
            store.set(settings),
            Err(format!(
                "Another account has the Claude config folder {work}"
            ))
        );
        let double = format!("{}//work", accounts.display());
        let mut settings = store.get().0;
        settings.claude.accounts.push(account("Double", &double));
        let saved = store.set(settings).unwrap();
        // Not marked as Hive's, so never deleted: refused, nothing removed.
        let marks: Vec<_> = saved
            .claude
            .accounts
            .iter()
            .map(|a| a.hive_folder)
            .collect();
        assert_eq!(marks, [true, false]);
        assert_eq!(
            store.remove_account(&double, true, &|_| None),
            Err(format!("Hive did not make {double}: it is never deleted"))
        );
        // The folder Hive spells is not deleted either while another spelling has it.
        assert_eq!(
            store.remove_account(&work, true, &|_| None),
            Err(format!(
                "Double has the folder {work} too: it is not deleted"
            ))
        );
        assert_eq!(store.account_dirs().len(), 2);
        // The alias goes without its folder; the real one and what it holds stay.
        let (_, why) = store.remove_account(&double, false, &|_| None).unwrap();
        assert_eq!(why, None);
        assert!(Path::new(&work).join(".claude.json").is_file());
        assert_eq!(store.account_dirs(), [work]);
    }

    #[cfg(unix)]
    #[test]
    fn removing_an_account_deletes_only_a_folder_hive_made() {
        let (tmp, store, accounts) = store_with_accounts();
        store.create_account("Work").unwrap();
        store.create_account("Kept").unwrap();
        let work = accounts.join("work");
        std::fs::write(work.join(".claude.json"), "{}").unwrap();
        let theirs = tmp.path().join(".claude-mine");
        std::fs::create_dir(&theirs).unwrap();
        let theirs = theirs.display().to_string();
        let mut settings = store.get().0;
        settings.claude.accounts.push(account("Mine", &theirs));
        store.set(settings).unwrap();
        // A folder Hive did not make is never deleted: refused, nothing removed.
        assert_eq!(
            store.remove_account(&theirs, true, &|_| None),
            Err(format!("Hive did not make {theirs}: it is never deleted"))
        );
        assert_eq!(store.account_dirs().len(), 3);
        // Removed and kept on disk, as before.
        let (settings, why) = store.remove_account(&theirs, false, &|_| None).unwrap();
        assert_eq!((settings.claude.accounts.len(), why), (2, None));
        assert!(Path::new(&theirs).is_dir());
        // Used by a space (22.5): refused before its folder is touched.
        let work = work.display().to_string();
        let used = |d: &str| (d == work).then(|| "Job".to_owned());
        assert_eq!(
            store.remove_account(&work, true, &used),
            Err(
                "Work is the Claude account of the space Job: choose another one for it first"
                    .into()
            )
        );
        assert_eq!(store.account_dirs().len(), 2);
        assert!(Path::new(&work).join(".claude.json").is_file());
        // Hive's own: deleted with what it holds.
        let (settings, why) = store.remove_account(&work, true, &|_| None).unwrap();
        assert_eq!((settings.claude.accounts.len(), why), (1, None));
        // Nothing of it left, set aside or not.
        assert_eq!(entries(&accounts), ["kept"]);
        assert!(!store.deleting());
        assert_eq!(
            store.remove_account(&work, false, &|_| None),
            Err(format!("No Claude account has the folder {work}"))
        );
        // Gone already: removed, and the reason said.
        let kept = accounts.join("kept").display().to_string();
        std::fs::remove_dir_all(&kept).unwrap();
        let (settings, why) = store.remove_account(&kept, true, &|_| None).unwrap();
        assert!(settings.claude.accounts.is_empty());
        assert!(why.unwrap().starts_with(&format!("Cannot delete {kept}: ")));
    }

    /// The names in the folder `dir`, sorted.
    #[cfg(unix)]
    fn entries(dir: &Path) -> Vec<String> {
        let entries = std::fs::read_dir(dir).unwrap();
        let mut names: Vec<_> = entries
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_being_deleted_is_no_accounts_again_and_its_name_is_free() {
        let (_tmp, store, accounts) = store_with_accounts();
        let had = store.create_account("Work").unwrap();
        let work = accounts.join("work");
        std::fs::write(work.join(".claude.json"), "{}").unwrap();
        let work = work.display().to_string();
        // Removed, its folder set aside, the delete not done yet (cut short by the service
        // ending, or still running).
        let (settings, aside) = store.take_account(&work, true, &|_| None).unwrap();
        assert!(settings.claude.accounts.is_empty());
        let aside = aside.unwrap().unwrap();
        assert!(aside.join(".claude.json").is_file());
        let names = entries(&accounts);
        let set_aside = |name: &String| name.starts_with(".work.deleting-");
        assert!(names.len() == 1 && set_aside(&names[0]), "{names:?}");
        assert!(store.deleting());
        // A save still listing it (made before the removal) is refused, with nothing saved.
        assert_eq!(
            store.set(had.clone()),
            Err(format!(
                "{work} is being deleted: its account was removed, and it cannot be added again"
            ))
        );
        assert!(store.account_dirs().is_empty());
        // The name is free: a new account of it is made, a new folder.
        store.create_account("Work").unwrap();
        assert_eq!(store.account_dirs(), std::slice::from_ref(&work));
        assert!(!Path::new(&work).join(".claude.json").exists());
        // The delete done: gone, and nothing is being deleted any more.
        assert_eq!(store.delete_aside(&work, &aside), None);
        assert_eq!(entries(&accounts), ["work"]);
        assert!(!store.deleting());
        // The new one removed as usual: then a save listing it is refused only for its folder
        // being gone.
        store.remove_account(&work, true, &|_| None).unwrap();
        assert_eq!(
            store.set(had),
            Err(format!("The Claude config folder: {work} is not a folder"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_set_aside_that_cannot_be_deleted_says_where_it_is() {
        use std::os::unix::fs::PermissionsExt;
        let (_tmp, store, accounts) = store_with_accounts();
        store.create_account("Work").unwrap();
        let locked = accounts.join("work/projects");
        std::fs::create_dir(&locked).unwrap();
        std::fs::write(locked.join("a.jsonl"), "").unwrap();
        let mode = std::fs::Permissions::from_mode;
        std::fs::set_permissions(&locked, mode(0o500)).unwrap();
        let work = accounts.join("work").display().to_string();
        let (settings, why) = store.remove_account(&work, true, &|_| None).unwrap();
        let names = entries(&accounts);
        assert_eq!(names.len(), 1, "{names:?}");
        let aside = accounts.join(&names[0]);
        std::fs::set_permissions(aside.join("projects"), mode(0o700)).unwrap();
        // Removed all the same; what is left is named, and is no longer being deleted.
        assert!(settings.claude.accounts.is_empty());
        let why = why.unwrap();
        assert!(why.starts_with(&format!("Cannot delete {work}: ")), "{why}");
        let left = format!("(what is left is in {})", aside.display());
        assert!(why.ends_with(&left), "{why}");
        assert!(!store.deleting());
    }

    /// A store with the home folder `home/` and two existing account folders, `a/` and `b/`,
    /// neither with a `CLAUDE.md`, and the settings listing `a/` (33.22).
    #[cfg(unix)]
    fn store_with_instructions() -> (tempfile::TempDir, Store, [String; 2]) {
        let (tmp, store, _) = store_with_accounts();
        let store = store.with_home(Some(tmp.path().join("home")));
        let dirs = ["a", "b"].map(|name| {
            let dir = tmp.path().join(name);
            std::fs::create_dir(&dir).unwrap();
            dir.display().to_string()
        });
        let mut settings = Settings::default();
        settings.claude.share_instructions = false;
        settings.claude.accounts.push(Account {
            name: "A".into(),
            config_dir: dirs[0].clone(),
            hive_folder: false,
        });
        store.set(settings).unwrap();
        (tmp, store, dirs)
    }

    #[cfg(unix)]
    fn has_file(dir: &str) -> bool {
        Path::new(dir).join("CLAUDE.md").exists()
    }

    #[test]
    fn every_account_imports_the_users_instructions_by_default_and_a_file_can_say_not() {
        assert!(Settings::default().claude.share_instructions);
        let (tmp, store) = store();
        let file = tmp.path().join("hive/settings.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        // A file from before 33.22.
        std::fs::write(
            &file,
            r#"{"claude": {"accounts": [], "share_sessions": true}}"#,
        )
        .unwrap();
        assert!(Store::load(file.clone()).get().0.claude.share_instructions);
        let mut off = Settings::default();
        off.claude.share_instructions = false;
        store.set(off).unwrap();
        assert!(!Store::load(file).get().0.claude.share_instructions);
    }

    #[cfg(unix)]
    #[test]
    fn turned_on_every_account_gets_the_import_and_off_nothing_is_written() {
        let (_tmp, store, [a, b]) = store_with_instructions();
        // Off: neither the start nor a new account writes.
        store.ensure_instructions();
        let mut settings = store.get().0;
        settings.claude.accounts.push(Account {
            name: "B".into(),
            config_dir: b.clone(),
            hive_folder: false,
        });
        let settings = store.set(settings).unwrap();
        assert!(!has_file(&a) && !has_file(&b));
        // Turned on: every account.
        let mut on = settings;
        on.claude.share_instructions = true;
        let on = store.set(on).unwrap();
        assert!(has_file(&a) && has_file(&b));
        // On already: a save of something else makes none again (the user took it away).
        std::fs::remove_file(Path::new(&a).join("CLAUDE.md")).unwrap();
        let mut other = on.clone();
        other.agents.silence_secs = 9;
        store.set(other).unwrap();
        assert!(!has_file(&a));
        // But the service's start does.
        store.ensure_instructions();
        assert!(has_file(&a));
    }

    #[cfg(unix)]
    #[test]
    fn a_new_account_gets_the_import_while_it_is_on() {
        let (tmp, store, [a, b]) = store_with_instructions();
        let mut on = store.get().0;
        on.claude.share_instructions = true;
        let on = store.set(on).unwrap();
        std::fs::remove_file(Path::new(&a).join("CLAUDE.md")).unwrap();
        // An existing folder added.
        let mut added = on;
        added.claude.accounts.push(Account {
            name: "B".into(),
            config_dir: b.clone(),
            hive_folder: false,
        });
        store.set(added).unwrap();
        assert!(has_file(&b) && !has_file(&a));
        // A folder Hive makes.
        store.create_account("Work").unwrap();
        let work = tmp.path().join("hive/accounts/work");
        assert_eq!(
            std::fs::read(work.join("CLAUDE.md")).unwrap(),
            b"@~/.claude/CLAUDE.md\n"
        );
        // Off: none.
        let mut off = store.get().0;
        off.claude.share_instructions = false;
        store.set(off).unwrap();
        store.create_account("Home").unwrap();
        assert!(!tmp.path().join("hive/accounts/home/CLAUDE.md").exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_users_own_claude_folder_never_gets_one_and_a_failure_stops_nothing() {
        let (tmp, store, [a, _]) = store_with_instructions();
        let global = tmp.path().join("home/.claude");
        std::fs::create_dir_all(&global).unwrap();
        let mut on = store.get().0;
        on.claude.share_instructions = true;
        let gone = tmp.path().join("gone").display().to_string();
        std::fs::create_dir(&gone).unwrap();
        for (name, dir) in [
            ("Home", global.display().to_string()),
            ("Gone", gone.clone()),
        ] {
            on.claude.accounts.push(Account {
                name: name.into(),
                config_dir: dir,
                hive_folder: false,
            });
        }
        std::fs::remove_dir(&gone).unwrap();
        // The folder gone: refused as a new account's, so saved before it went.
        std::fs::create_dir(&gone).unwrap();
        store.set(on).unwrap();
        assert!(!global.join("CLAUDE.md").exists());
        assert!(has_file(&a));
        // One whose folder is gone is logged; the others still get theirs.
        std::fs::remove_file(Path::new(&a).join("CLAUDE.md")).unwrap();
        std::fs::remove_file(Path::new(&gone).join("CLAUDE.md")).unwrap();
        std::fs::remove_dir(&gone).unwrap();
        store.ensure_instructions();
        assert!(has_file(&a));
        // Listed in the accounts' order, but `~/.claude` itself.
        let listed = store.instructions();
        let dirs: Vec<_> = listed.iter().map(|i| i.config_dir.as_str()).collect();
        assert_eq!(dirs, [a.as_str(), gone.as_str()]);
        assert_eq!(listed[0].state, hive_protocol::InstructionsState::Imported);
    }

    #[cfg(unix)]
    #[test]
    fn the_button_adds_the_import_to_a_known_account_only_and_says_why_not() {
        let (tmp, store, [a, b]) = store_with_instructions();
        let file = Path::new(&a).join("CLAUDE.md");
        std::fs::write(&file, "# Mine\n").unwrap();
        let states = store.import_instructions(&a);
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].state, InstructionsState::Imported);
        assert_eq!(states[0].error, None);
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "@~/.claude/CLAUDE.md\n# Mine\n"
        );
        // Whatever the switch says (it is off here), but never for a folder no account has:
        // why, on an entry for that folder.
        let unknown = store.import_instructions(&b);
        let refused = AccountInstructions {
            config_dir: b.clone(),
            state: InstructionsState::Unreadable,
            error: Some(format!("No Claude account has the folder {b}")),
        };
        assert_eq!(unknown, [states[0].clone(), refused]);
        assert!(!has_file(&b));
        // A link: why, on its account.
        std::fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink(tmp.path().join("elsewhere"), &file).unwrap();
        let states = store.import_instructions(&a);
        assert_eq!(states[0].state, InstructionsState::Link);
        let why = format!(
            "{} is a link: add @~/.claude/CLAUDE.md to the file it leads to",
            file.display()
        );
        assert_eq!(states[0].error, Some(why));
        // An unreadable one keeps its own reason when the add fails the same way.
        std::fs::remove_file(&file).unwrap();
        nix::unistd::mkfifo(&file, nix::sys::stat::Mode::from_bits_truncate(0o600)).unwrap();
        let states = store.import_instructions(&a);
        assert_eq!(states[0].state, InstructionsState::Unreadable);
        let why = format!("Cannot read {}: not a regular file", file.display());
        assert_eq!(states[0].error, Some(why));
        // The account that is `~/.claude` itself: refused, and listed without it.
        let global = tmp.path().join("home/.claude");
        std::fs::create_dir_all(&global).unwrap();
        let global = global.display().to_string();
        let mut with = store.get().0;
        with.claude.accounts.push(Account {
            name: "Home".into(),
            config_dir: global.clone(),
            hive_folder: false,
        });
        store.set(with).unwrap();
        let states = store.import_instructions(&global);
        let dirs: Vec<_> = states.iter().map(|s| s.config_dir.as_str()).collect();
        assert_eq!(dirs, [a.as_str(), global.as_str()]);
        assert_eq!(states[1].state, InstructionsState::Unreadable);
        let why = format!("{global} is ~/.claude itself");
        assert_eq!(states[1].error, Some(why));
        // Listed without it otherwise.
        let dirs = store.instructions().into_iter().map(|s| s.config_dir);
        assert_eq!(dirs.collect::<Vec<_>>(), [a.as_str()]);
        assert!(!Path::new(&global).join("CLAUDE.md").exists());
    }

    #[test]
    fn the_change_of_the_languages_answers_is_whole_or_nothing() {
        use std::cell::Cell;
        let (_tmp, store) = store();
        let written = || std::fs::read_to_string(store.file()).ok();
        let answers = |json: serde_json::Value| serde_json::from_value::<Answers>(json).unwrap();
        let yes = || answers(serde_json::json!({"/r": {"rust": true}, "/gone": {"rust": true}}));
        // Nothing to change: recorded, and no file is made of the defaults.
        let recorded = Cell::new(0);
        let record = || {
            recorded.set(recorded.get() + 1);
            Ok(())
        };
        assert_eq!(store.change_code(yes(), &record), Ok(false));
        assert_eq!((recorded.get(), written()), (1, None));
        let before = serde_json::json!({"projects": {
            "/r": {"code": true, "code_languages": {"go": false, "zig": "later", "vue": "before"}},
            "/no": {"code": false},
        }});
        std::fs::create_dir_all(store.file().parent().unwrap()).unwrap();
        std::fs::write(store.file(), before.to_string()).unwrap();
        let store = Store::load(store.file().to_owned());
        let start = store.get().0;
        let all = answers(serde_json::json!({
            "/r": {"rust": true, "go": true, "zig": true, "vue": true, "py": "before"},
            "/no": {"rust": true},
        }));
        // Not recorded: the settings are again what they were, in the file too.
        let refuse = || Err("full".to_owned());
        assert_eq!(store.change_code(all.clone(), &refuse), Err("full".into()));
        assert_eq!(store.get().0, start);
        assert_eq!(Store::load(store.file().to_owned()).get().0, start);
        // Only where what was said before stands; the old answer stays for an older Hive.
        assert_eq!(store.change_code(all.clone(), &record), Ok(true));
        let kept = Store::load(store.file().to_owned()).get().0;
        assert_eq!(kept, store.get().0);
        assert_eq!(kept.projects["/r"].code, Some(true));
        assert_eq!(
            serde_json::json!(kept.projects["/r"].code_languages),
            serde_json::json!({
                "go": false, "py": "before", "rust": true, "vue": true, "zig": "later",
            })
        );
        assert_eq!(kept.projects["/no"], start.projects["/no"]);
        // A second time nothing changes, and a failure then has nothing to give back.
        assert_eq!(store.change_code(all.clone(), &record), Ok(false));
        assert_eq!(store.change_code(all, &refuse), Err("full".into()));
        assert_eq!(store.get().0, kept);
        // A file that was ignored is the user's to mend.
        recorded.set(0);
        std::fs::write(store.file(), "{").unwrap();
        let broken = Store::load(store.file().to_owned());
        assert!(broken.change_code(yes(), &record).is_err());
        assert_eq!((recorded.get(), &*written().unwrap()), (0, "{"));
    }

    #[cfg(unix)]
    #[test]
    fn settings_that_cannot_be_written_are_not_changed_nor_the_change_recorded() {
        let (tmp, store) = store();
        let before = r#"{"projects": {"/r": {"code": true}}}"#;
        std::fs::create_dir_all(tmp.path().join("hive")).unwrap();
        std::fs::write(store.file(), before).unwrap();
        let store = Store::load(store.file().to_owned());
        let yes = || Answers::from([("/r".into(), [("rust".into(), true.into())].into())]);
        let start = store.get().0;
        let away = tmp.path().join("away");
        // Its folder is gone, a file in its place.
        let hide = || {
            std::fs::rename(tmp.path().join("hive"), &away).unwrap();
            std::fs::write(tmp.path().join("hive"), "").unwrap();
        };
        let recorded = std::cell::Cell::new(false);
        let record = || {
            recorded.set(true);
            hide();
            Err("full".to_owned())
        };
        hide();
        let why = store.change_code(yes(), &record).unwrap_err();
        assert!(!recorded.get());
        assert!(why.starts_with("Cannot save "), "{why}");
        assert_eq!(store.get().0, start);
        // Nor what they were given back, when that is what fails: it is said.
        std::fs::remove_file(tmp.path().join("hive")).unwrap();
        std::fs::rename(&away, tmp.path().join("hive")).unwrap();
        let why = store.change_code(yes(), &record).unwrap_err();
        let said = "full; and the settings stay changed: Cannot save ";
        assert!(why.starts_with(said), "{why}");
        assert_eq!(store.get().0.projects["/r"].answer("rust"), Some(true));
    }
}

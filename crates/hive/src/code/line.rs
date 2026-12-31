//! The editor's line (38.21d, `docs/spike/plugins-languages.md` §6.5, §7): why no server runs for
//! a file of a language, and what the user can do about it. The sentences are Hive's, the same
//! for every plugin.
//!
//! - **The answer** is one for each project and language, of the settings and of what was found
//!   ([`State::answer`]); a project refused as a whole starts nothing and is offered nothing, nor
//!   is a language turned off.
//! - **The offer** of Hive's server is made once for each language on this Mac, when its line is
//!   first shown ([`Offers::make`]); it stays until "Not now", until the server is installed, or
//!   until no file of the language was open for a minute.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hive_protocol::servers::{ServerFailureKind, StoredServer};
use hive_protocol::{CodeHelp, CodeLanguage, CodeState, Settings};

use super::languages::Plugged;
use super::{Key, Manager, May, State, Status, discover, starting};
use crate::plugins::manifest::language::{Access, Need};
use crate::ring::Ring;
use crate::servers::fetch::Changed;

/// The most characters of a project's name in a sentence.
const PROJECT_NAME: usize = 64;
/// How long an offer stands once no file of its language is open.
const KEPT: Duration = Duration::from_secs(60);

/// What was found when a server was looked for.
pub(super) struct Looked {
    /// Its program, and the language it was found from ([`State::language`]).
    pub found: Option<discover::Server>,
    pub language: Option<Arc<Plugged>>,
    /// Whether `found` is Hive's own copy.
    pub copy: bool,
    /// The program it needs that is not on the login `PATH`; never of one that
    /// [`was_there`](Self::was_there).
    pub lacks: Option<Need>,
    /// Whether it was looked for as the server of a project that allowed it ([`State::checks`]).
    pub checked: bool,
    /// Whether it could not start limited to its project: it is not tried again until it is
    /// looked for again ("Restart", a copy installed).
    pub unconfined: bool,
    /// Why Hive's own copy cannot be used: its folder is not Hive's own.
    pub refused: Option<String>,
    /// That, or why it did not start.
    pub log: Option<Arc<Mutex<Ring>>>,
}

impl Looked {
    /// Whether it still says what serves `language` ([`State::serves`]).
    pub fn stands(&self, state: &State, language: &str) -> bool {
        let language_now = self.language.as_ref();
        match &self.found {
            Some(found) => state.serves(language, found, language_now),
            None => language_now == state.language(language),
        }
    }

    /// Whether the one answer a project had for every language before 38.21d covers it: a server
    /// that ran then (the user's own entry of the settings, a program of Hive's own languages),
    /// never a copy installed since nor another plugin's.
    pub fn was_there(&self) -> bool {
        let own = self.found.as_ref().and_then(|found| found.own.as_ref());
        let own = own.is_some_and(|own| !own.plugin);
        let shipped = self.language.as_ref().is_some_and(|l| l.shipped);
        own || (shipped && self.found.is_some() && !self.copy)
    }
}

/// A language a project can be asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Askable {
    pub id: String,
    pub name: String,
    /// Whether the one answer for every language given before 38.21d is about it too: the
    /// user's own of the settings and Hive's ([`Looked::was_there`]).
    pub before: bool,
    /// Whether Hive's own copy of it runs limited in a project never asked: there is one, or it
    /// comes with the app ([`super::Host::carried`]).
    pub limited: bool,
    /// The worktrees where that failed: nothing limits it there, and the user is asked.
    pub unlimited: BTreeSet<PathBuf>,
}

/// The servers Hive can install, and the languages one was offered for.
#[derive(Default)]
pub(super) struct Offers {
    /// 38.21a's store, by plugin; empty on a remote service.
    store: BTreeMap<String, StoredServer>,
    /// The languages offered on this Mac, now or before (`plugins.json`).
    made: BTreeSet<String>,
    /// Those whose offer still stands, and when the last file of each was closed.
    standing: BTreeMap<String, Option<Instant>>,
}

impl Offers {
    /// `language`'s server is offered now.
    pub fn make(&mut self, language: &str) {
        if self.made.insert(language.to_owned()) {
            self.standing.insert(language.to_owned(), None);
        }
    }

    /// The server Hive can install for `language`: its own language, a build for this computer,
    /// and the server its manifest names.
    fn installable(&self, language: &Plugged) -> Option<(&StoredServer, u64)> {
        let server = (self.store.get(&language.plugin))
            .filter(|s| language.stored() && s.name == language.language.server.name)?;
        Some((server, server.offered.as_ref()?.bytes))
    }
}

impl State {
    /// The user's answer for `language`'s server in `project`, which `looked` found; `None` when
    /// never asked. Of the settings and `looked` alone.
    fn answer(&self, language: &str, project: &str, looked: &Looked) -> Option<bool> {
        let settings = self.settings.projects.get(project)?;
        let before = settings.before(language) && looked.was_there();
        settings.answer(language).or(before.then_some(true))
    }

    /// What `key`'s server, as `looked` found it, may do in `project` (38.21b2, spike §6.4), or
    /// why it does not run: refused or off, not found, or the question.
    pub(super) fn may(&self, key: &Key, project: &str, looked: &Looked) -> Result<May, Status> {
        if let Some(status) = self.gate(key, project) {
            return Err(status);
        }
        let name = self.languages.name(&key.1);
        if looked.found.is_none() {
            return Err(self.absent(key, &name, looked.refused.as_deref()));
        }
        if self.answer(&key.1, project, looked) == Some(true) {
            return Ok(May::Run);
        }
        match looked.copy && self.limits(&key.1) && !looked.unconfined {
            true => Ok(May::Read),
            false => Err(self.question(key, project, (&name, looked))),
        }
    }

    /// [`State::may`] of what was found; `None` when it may not run, or nothing was.
    pub(super) fn may_run(&self, key: &Key, project: &str) -> Option<May> {
        self.may(key, project, self.looked.get(key)?).ok()
    }

    /// Whether Hive's own copy of `language`'s server can be limited to a project never asked
    /// about it: it only reads, and there is a sandbox.
    pub(super) fn limits(&self, language: &str) -> bool {
        self.confines && self.language(language).is_some_and(|l| l.reads())
    }

    /// Whether a program of `project` may run to be checked while `language`'s server is looked
    /// for: the server it would be is allowed.
    pub(super) fn checks(&self, language: &str, project: &str) -> bool {
        let shipped = self.language(language).is_some_and(|l| l.shipped);
        (self.settings.projects.get(project)).is_some_and(|settings| {
            settings.answer(language) == Some(true) || (shipped && settings.before(language))
        })
    }

    /// Why no server of `key` runs in `project` whatever is found, as the settings say: refused,
    /// or off.
    pub(super) fn gate(&self, key: &Key, project: &str) -> Option<Status> {
        let settings = self.settings.projects.get(project);
        if settings.is_some_and(|settings| settings.answer(&key.1) == Some(false)) {
            return Some(self.refused());
        }
        self.settings.code.off.contains(&key.1).then(|| {
            let name = self.languages.name(&key.1);
            Status::new(CodeState::Off, format!("{name}: off in Settings"))
        })
    }

    /// Whether `key`'s server is to be looked for in `project`: neither refused nor off.
    pub(super) fn sought(&self, key: &Key, project: &str) -> bool {
        self.gate(key, project).is_none()
    }

    /// Whether `key`'s server, which does not run, is to be looked for in `project`: one found
    /// there already, for the answer there is, waits for another.
    pub(super) fn to_look(&self, key: &Key, project: &str) -> bool {
        let waits = self.looked.get(key).is_some_and(|looked| {
            looked.found.is_some()
                && looked.checked == self.checks(&key.1, project)
                && self.may(key, project, looked).is_err()
        });
        self.sought(key, project) && !waits
    }

    /// The files' servers: each worktree and language with a file open that a server may see,
    /// and its project.
    pub(super) fn open(&self) -> BTreeMap<Key, String> {
        (self.docs.iter())
            .filter(|(_, doc)| doc.text.is_some())
            .map(|((w, _), doc)| ((w.clone(), doc.language.clone()), doc.project.clone()))
            .collect()
    }

    /// An offer stands only while a file of its language is open, or was less than [`KEPT`] ago:
    /// the editor closes one to show another.
    pub(super) fn end_offers(&mut self, now: Instant) {
        let open: BTreeSet<&String> = self.docs.values().map(|doc| &doc.language).collect();
        self.offers.standing.retain(|language, closed| {
            let over = closed.is_some_and(|at| now.duration_since(at) >= KEPT);
            *closed = match open.contains(language) {
                true => None,
                false => closed.or(Some(now)),
            };
            !over
        });
    }

    /// The language is not allowed in the project: nothing is shown here, where Settings →
    /// Plugins shows it; a remote host's answers are shown nowhere else.
    fn refused(&self) -> Status {
        let why = "Not allowed for this project".to_owned();
        Status::new(CodeState::NotTrusted, self.remote.is_some().then_some(why))
    }

    /// Why no server of `key` runs in `project`, which neither refused it nor has it off.
    pub(super) fn idle(&self, key: &Key, project: &str) -> Status {
        let name = self.languages.name(&key.1);
        let Some(looked) = self.looked.get(key) else {
            // It is being looked for.
            return starting(&name);
        };
        if let Err(status) = self.may(key, project, looked) {
            return status;
        }
        match &looked.lacks {
            Some(need) => Status {
                help: Some(CodeHelp::Tool {
                    name: need.name.clone(),
                    url: need.url.clone(),
                }),
                ..Status::new(
                    CodeState::NeedsTool,
                    format!("{name} needs {}, which is not on your PATH.", need.program),
                )
            },
            // It starts.
            None => starting(&name),
        }
    }

    /// The question about `key`'s server in `project`, as `looked` found it. Only Hive's own copy
    /// is known to do no more than its manifest says: any other may run the project's code.
    fn question(&self, key: &Key, project: &str, (name, looked): (&str, &Looked)) -> Status {
        let unconfined = looked.unconfined;
        let folder = Path::new(project).file_name().unwrap_or_default();
        let shop = crate::adapter::clip(&folder.to_string_lossy(), PROJECT_NAME);
        let access = self.language(&key.1).map(|l| l.language.server.access);
        let failed = match unconfined {
            true => format!("macOS could not limit {name}'s server. "),
            false => String::new(),
        };
        let does = match access.filter(|_| looked.copy) {
            Some(Access::Read) => {
                let here = match self.os {
                    "macos" => "this Mac",
                    _ => "this computer",
                };
                let place = self.remote.as_deref().unwrap_or(here);
                format!(
                    "Nothing limits {name}'s server on {place}: it can read your files and run programs there, as you."
                )
            }
            _ => format!("{name}'s server can run this project's code and any program, as you."),
        };
        Status {
            help: unconfined.then_some(CodeHelp::Unconfined),
            ..Status::new(
                CodeState::Ask,
                format!("{failed}{does} Allow it in {shop}?"),
            )
        }
    }

    /// No server of `key` was found: what Hive can do about it.
    fn absent(&self, key: &Key, name: &str, refused: Option<&str>) -> Status {
        let program = self.languages.program(&self.settings.code, &key.1);
        // No server known for it at all (its entry gone): as a file of no language.
        if program.is_empty() {
            return Status::new(CodeState::Unsupported, None);
        }
        let message = format!("No {name} server: {program} not found on PATH");
        let Some(language) = self.language(&key.1) else {
            return Status::new(CodeState::Missing, message);
        };
        if let Some((server, size)) = self.offers.installable(language) {
            let help = CodeHelp::Server {
                plugin: server.plugin.clone(),
                size,
                report: server.failed.as_ref().is_some_and(|f| wrong(f.kind)),
            };
            return Status {
                help: Some(help),
                ..self.offer(&key.1, name, (server, refused))
            };
        }
        // Its copy is there, and what it may not be used for is known: it was withdrawn, and Hive
        // has no other.
        if let Some(why) = refused {
            return unusable(name, why);
        }
        match &language.language.server.setup {
            Some(command) => Status {
                help: Some(CodeHelp::Command {
                    command: command.clone(),
                }),
                ..Status::new(CodeState::Command, message)
            },
            None => Status::new(CodeState::Missing, message),
        }
    }

    /// Hive can install `server` for `language`: its download, how the last one ended, the
    /// offer, or nothing once it was offered.
    fn offer(
        &self,
        language: &str,
        name: &str,
        (server, refused): (&StoredServer, Option<&str>),
    ) -> Status {
        if let Some(download) = server.download {
            let mb = |bytes: u64| format!("{:.1}", bytes as f64 / 1e6);
            let (received, size) = (mb(download.received), mb(download.size));
            return Status {
                progress: Some(format!("{received} of {size} MB")),
                ..Status::new(CodeState::Installing, format!("Installing {name}"))
            };
        }
        if let Some(failed) = &server.failed {
            return Status::new(CodeState::Failed, failed.message.clone());
        }
        if let Some(why) = refused {
            return unusable(name, why);
        }
        if server.installed.is_some() {
            return Status::new(CodeState::Damaged, format!("{name}'s files are damaged"));
        }
        let offers = &self.offers;
        let offered = offers.made.contains(language) && !offers.standing.contains_key(language);
        match offered {
            true => Status::new(CodeState::Missing, None),
            false => Status::new(
                CodeState::Offer,
                format!("{name} can show definitions, references and errors here."),
            ),
        }
    }
}

/// Hive's own copy of `name`'s server is there and is not to be used: why.
fn unusable(name: &str, why: &str) -> Status {
    let message = format!("Hive cannot use its copy of {name}'s server: {why}");
    Status::new(CodeState::Failed, message)
}

/// Whether a failure is of the file itself, which another try will not mend.
fn wrong(kind: ServerFailureKind) -> bool {
    use ServerFailureKind::{Archive, Mismatch, Publisher};
    matches!(kind, Mismatch | Archive | Publisher)
}

impl Manager {
    /// The servers Hive can install (38.21a's store) and the languages offered before, once
    /// each: what is known already stays, being newer.
    pub fn set_offers(&self, servers: Vec<StoredServer>, made: BTreeSet<String>) {
        let offers = &mut self.state().offers;
        for server in servers {
            offers.store.entry(server.plugin.clone()).or_insert(server);
        }
        offers.made.extend(made);
    }

    /// "Not now" to the offer of `language`'s server: every app hears it is gone.
    pub fn dismiss_offer(&self, language: &str) {
        let mut state = self.state();
        state.offers.standing.remove(language);
        for (key, project) in state.open() {
            if key.1 == language {
                self.publish(&mut state, &key, &project);
            }
        }
    }

    /// A server of the store changed: every app hears what changed for its open files. One that
    /// was just installed starts where it is allowed, and one removed stops. What is there
    /// instead is looked for apart, since that may wait for the install these changes are of; what
    /// is returned closes once it is done.
    pub fn store_changed(&self, changed: Changed) -> std::sync::mpsc::Receiver<()> {
        let (server, gone) = (changed.server, changed.removed);
        let again = {
            let mut state = self.state();
            let open = state.open();
            let before: Vec<Status> = (open.iter())
                .map(|(key, project)| self.current(&mut state, key, project))
                .collect();
            let plugin = server.plugin.clone();
            // Taken: its removal does not make the offer again.
            if server.installed.is_some() {
                let State {
                    languages, offers, ..
                } = &mut *state;
                for language in languages.iter().filter(|l| l.plugin == plugin) {
                    offers.standing.remove(&language.language.id);
                }
            }
            let was = (state.offers.store).insert(plugin.clone(), server.clone());
            // For who is looking for one now ([`Manager::look`]).
            state.removals += u64::from(gone);
            let changed = was.is_none_or(|was| {
                gone || was.installed != server.installed
                    // Withdrawn no more, it may be used again.
                    || was.withdrawn != server.withdrawn
                    || (was.download.is_some() && server.download.is_none())
            });
            let of = |language: &Option<Arc<Plugged>>| {
                language.as_ref().is_some_and(|l| l.plugin == plugin)
            };
            // Its copy is no longer what was found, for the files closed since either.
            if gone {
                state.looked.retain(|_, l| !(l.copy && of(&l.language)));
            }
            let copies: Vec<Key> = (state.servers.iter())
                .filter(|(_, s)| gone && s.stored.is_some() && of(&s.language))
                .map(|(key, _)| key.clone())
                .collect();
            for key in &copies {
                self.remove(&mut state, key);
            }
            let mut again = Vec::new();
            for ((key, project), before) in open.into_iter().zip(before) {
                let looked = state.looked.get(&key);
                // In a project never asked, a copy that can be limited comes first.
                let first = state.limits(&key.1) && !state.checks(&key.1, &project);
                let found = looked.is_some_and(|l| l.found.is_some() && !l.copy) && !first;
                let served = found || state.servers.contains_key(&key);
                let theirs = state.language(&key.1).is_some_and(|l| l.plugin == plugin);
                // One on its way says so when it has ended.
                let changed = (changed || looked.is_none()) && server.download.is_none();
                if changed && theirs && !served && state.sought(&key, &project) {
                    again.push((key, project, before));
                } else if self.current(&mut state, &key, &project) != before {
                    self.publish(&mut state, &key, &project);
                }
            }
            again
        };
        self.look_each(again)
    }

    /// Whether `program` is in a followed project or one of its worktrees. Blocks.
    pub fn in_projects(&self, program: &Path) -> bool {
        let folders = (self.host().folders)();
        (folders.iter()).any(|folder| discover::inside(folder, program))
    }

    /// The languages Hive can install a server for, with none found: neither its own copy nor
    /// one on the login `PATH` `path`. Blocks: a program found may be checked.
    pub fn available(&self, settings: &Settings, path: &OsString) -> Vec<CodeLanguage> {
        let languages = self.languages();
        let home = self.host().home.clone();
        let offered = |l: &Arc<Plugged>| {
            let state = self.state();
            let (server, size) = state.offers.installable(l)?;
            let free = server.installed.is_none() && server.download.is_none();
            let served = settings.code.off.contains(&l.language.id)
                || discover::own(&settings.code, &l.language.id).is_some();
            (free && !served).then(|| CodeLanguage {
                plugin: l.plugin.clone(),
                name: l.language.name.clone(),
                size,
            })
        };
        let host = self.host();
        (languages.iter())
            .filter_map(|l| Some((l, offered(l)?)))
            // One the app installs by itself has nothing to download.
            .filter(|(l, _)| !(host.carried)(&l.plugin))
            .filter(|(l, _)| {
                let id = l.language.id.as_str();
                // No worktree: only what is on the `PATH` counts, and of no project's answer.
                let may = |program: &Path| !self.in_projects(program);
                let path = languages.reach(Some(id), path, home.as_deref());
                (languages.look(&settings.code, (id, None), &path, &may)).is_none()
            })
            .map(|(_, language)| language)
            .collect()
    }

    /// Whether the store has `plugin`'s server.
    fn installed(&self, plugin: &str) -> bool {
        let state = self.state();
        let server = state.offers.store.get(plugin);
        server.is_some_and(|server| server.installed.is_some())
    }

    /// The languages whose server a project can be asked about: the settings' own first, then
    /// those in use. Blocks on the disk.
    pub fn askable(&self, settings: &Settings) -> Vec<Askable> {
        let languages = self.languages();
        let host = self.host();
        let limited = |id: &str| {
            // Off, it does not run at all.
            if settings.code.off.iter().any(|off| off == id) {
                return false;
            }
            let language = languages.get(&settings.code, id);
            language.is_some_and(|l| {
                let limits = self.state().confines && l.stored() && l.reads();
                limits && (self.installed(&l.plugin) || (host.carried)(&l.plugin))
            }) && discover::own(&settings.code, id).is_none()
        };
        let unlimited = |id: &str| {
            let state = self.state();
            let failed = state.looked.iter().filter(|(_, looked)| looked.unconfined);
            let of = failed.filter(|((_, language), _)| language == id);
            of.map(|((worktree, _), _)| worktree.into()).collect()
        };
        let own = settings
            .code
            .servers
            .iter()
            .map(|s| (&s.language, !s.plugin));
        let theirs = languages.iter().map(|l| (&l.language.id, l.shipped));
        let mut seen = BTreeSet::new();
        (own.chain(theirs))
            .filter(|(id, _)| seen.insert(*id))
            .map(|(id, before)| Askable {
                id: id.clone(),
                name: languages.name(id),
                before,
                limited: limited(id),
                unlimited: unlimited(id),
            })
            .collect()
    }
}

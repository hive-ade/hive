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
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hive_protocol::servers::{ServerFailureKind, StoredServer};
use hive_protocol::{CodeHelp, CodeLanguage, CodeState, Settings};

use super::languages::Plugged;
use super::{Key, Manager, State, Status, discover, starting};
use crate::plugins::manifest::language::{Access, Need};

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
            .filter(|s| language.shipped && s.name == language.language.server.name)?;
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

    /// Whether `key`'s server, as it was found, may run in `project`: allowed, and not off.
    pub(super) fn allowed(&self, key: &Key, project: &str) -> bool {
        let looked = self.looked.get(key);
        let yes = looked.is_some_and(|l| self.answer(&key.1, project, l) == Some(true));
        yes && self.sought(key, project)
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
    /// there already waits for the user's answer.
    pub(super) fn to_look(&self, key: &Key, project: &str) -> bool {
        let found = self.looked.get(key).is_some_and(|l| l.found.is_some());
        self.sought(key, project) && (!found || self.allowed(key, project))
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
        match self.looked.get(key) {
            Some(looked) if looked.found.is_none() => self.absent(key, &name),
            Some(_) if !self.allowed(key, project) => self.question(key, project, &name),
            Some(Looked {
                lacks: Some(need), ..
            }) => Status {
                help: Some(CodeHelp::Tool {
                    name: need.name.clone(),
                    url: need.url.clone(),
                }),
                ..Status::new(
                    CodeState::NeedsTool,
                    format!("{name} needs {}, which is not on your PATH.", need.program),
                )
            },
            // It is being looked for, or it starts.
            _ => starting(&name),
        }
    }

    /// The question about `key`'s server in `project`.
    fn question(&self, key: &Key, project: &str, name: &str) -> Status {
        let folder = Path::new(project).file_name().unwrap_or_default();
        let shop = crate::adapter::clip(&folder.to_string_lossy(), PROJECT_NAME);
        let access = self.language(&key.1).map(|l| l.language.server.access);
        let does = match access {
            Some(Access::Read) => {
                let place = self.remote.as_deref().unwrap_or("this Mac");
                format!(
                    "Nothing limits {name}'s server on {place}: it can read your files and run programs there, as you."
                )
            }
            _ => format!("{name}'s server can run this project's code and any program, as you."),
        };
        Status::new(CodeState::Ask, format!("{does} Allow it in {shop}?"))
    }

    /// No server of `key` was found: what Hive can do about it.
    fn absent(&self, key: &Key, name: &str) -> Status {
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
                ..self.offer(&key.1, name, server)
            };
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
    fn offer(&self, language: &str, name: &str, server: &StoredServer) -> Status {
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
    /// was just installed starts where it is allowed, and one removed stops.
    pub fn store_changed(&self, server: StoredServer) {
        let ended = {
            let mut state = self.state();
            let open = state.open();
            let before: Vec<Status> = (open.iter())
                .map(|(key, project)| self.current(&mut state, key, project))
                .collect();
            let plugin = server.plugin.clone();
            let gone = server.installed.is_none();
            // Taken: its removal does not make the offer again.
            if !gone {
                let State {
                    languages, offers, ..
                } = &mut *state;
                for language in languages.iter().filter(|l| l.plugin == plugin) {
                    offers.standing.remove(&language.language.id);
                }
            }
            let was = (state.offers.store).insert(plugin.clone(), server.clone());
            let changed = was.is_none_or(|was| {
                was.installed != server.installed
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
                let found = looked.is_some_and(|l| l.found.is_some() && !l.copy);
                let served = found || state.servers.contains_key(&key);
                let theirs = state.language(&key.1).is_some_and(|l| l.plugin == plugin);
                let changed = changed || looked.is_none();
                if changed && theirs && !served && state.sought(&key, &project) {
                    again.push((key, project, before));
                } else if self.current(&mut state, &key, &project) != before {
                    self.publish(&mut state, &key, &project);
                }
            }
            again
        };
        for (key, project, before) in ended {
            self.ensure(&key, &project);
            let mut state = self.state();
            if self.current(&mut state, &key, &project) != before {
                self.publish(&mut state, &key, &project);
            }
        }
    }

    /// The languages Hive can install a server for, with none found: neither its own copy nor
    /// one on the login `PATH` `path`. Blocks: a program found may be checked.
    pub fn available(&self, settings: &Settings, path: &OsString) -> Vec<CodeLanguage> {
        let languages = self.languages();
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
        (languages.iter())
            .filter_map(|l| Some((l, offered(l)?)))
            .filter(|(l, _)| {
                let id = l.language.id.as_str();
                // No worktree: only what is on the `PATH` counts.
                (languages.look(&settings.code, (id, None), path, false)).is_none()
            })
            .map(|(_, language)| language)
            .collect()
    }

    /// The languages whose server a project can be asked about: the settings' own first, then
    /// those in use.
    pub fn askable(&self, settings: &Settings) -> Vec<Askable> {
        let languages = self.languages();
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
            })
            .collect()
    }

    /// The languages that `project`'s one "allowed" from before 38.21d stands for, but for
    /// `refused`: those of its kind ([`Askable::before`]) with a server of the user's in the
    /// project or on the login `PATH` `path`. Blocks, as [`Manager::available`].
    pub fn covered(
        &self,
        settings: &Settings,
        (project, refused): (&str, &str),
        path: &OsString,
    ) -> Vec<String> {
        let Some(answers) = settings.projects.get(project) else {
            return Vec::new();
        };
        let languages = self.languages();
        let root = Some(Path::new(project));
        (self.askable(settings).into_iter())
            .filter(|l| l.before && l.id != refused && answers.before(&l.id))
            .filter(|l| (languages.look(&settings.code, (&l.id, root), path, true)).is_some())
            .map(|l| l.id)
            .collect()
    }
}

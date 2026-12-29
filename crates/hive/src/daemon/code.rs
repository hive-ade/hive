//! Code intelligence's requests (30.2a, `hive::code`): a file opened, edited and closed in the
//! editor, a server restarted, a project allowed, a server's log and the servers Settings
//! lists. The owner's alone ([`super::roles`]); every app hears of each server's status.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hive_protocol::{
    CODE_TEXT_LIMIT, CodeAnswer, CodeProject, CodeSource, CodeState, Control, Project,
    ProjectSettings,
};

use super::State;
use super::session::Session;
use crate::code::references::{self, Kind, Located};
use crate::code::sandbox::Sandbox;
use crate::code::{Askable, Host, NoCopy, discover, outline};
use crate::file;
use crate::plugins::store;
use crate::projects::Projects;

/// Drives the language servers and sends their statuses to every app (an open file's
/// diagnostics to the session that has it), until the servers are shut down (the service ends).
pub(super) async fn drive(state: Arc<State>) {
    let taken = state
        .code_driver
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    if let Some((driver, mut statuses)) = taken {
        let manager = state.code.clone();
        let running = manager.run(driver);
        tokio::pin!(running);
        loop {
            tokio::select! {
                Some(out) = statuses.recv() => state.code_out(out).await,
                () = &mut running => return,
            }
        }
    }
}

/// The most characters of a computer's name shown.
const HOST_NAME: usize = 64;

/// What this service gives the language servers: Hive's own copies, from its store (38.21a,
/// 38.21c), of which a `remote` service has none, its computer's name to ask with, the sandbox,
/// in `cache` (`~/.hive/cache`), where it can limit them (38.21b2), and where each worktree's
/// files and the projects' folders are.
pub(super) fn host(state: &Arc<State>, cache: PathBuf, remote: bool) -> Host {
    let state = Arc::downgrade(state);
    let (store, app, tree) = (state.clone(), state.clone(), state.clone());
    let name = || host_name(Path::new("/proc/sys/kernel/hostname"));
    Host {
        stored: Box::new(move |plugin| {
            let here = store.upgrade().filter(|_| !remote);
            here.ok_or(NoCopy::NotInstalled)?.server_copy(plugin)
        }),
        carried: Box::new(move |plugin| {
            let here = app.upgrade().filter(|_| !remote);
            here.is_some_and(|state| state.server_carried(plugin))
        }),
        sandbox: Sandbox::here(cache, remote),
        tree: Box::new(move |worktree| {
            let state = tree.upgrade().ok_or(io::ErrorKind::NotConnected)?;
            state.projects.tree(worktree)
        }),
        remote: remote.then(name),
        os: std::env::consts::OS,
        folders: Box::new(move || {
            let state = state.upgrade();
            (state.map(|state| folders(&state.projects))).unwrap_or_default()
        }),
        home: home(),
    }
}

/// The user's home folder.
fn home() -> Option<PathBuf> {
    std::env::var_os(crate::dirs::HOME).map(PathBuf::from)
}

/// The folders of every followed project and its worktrees; a group's own only when its files
/// are a project's.
fn folders(projects: &Projects) -> Vec<PathBuf> {
    let list = projects.list().into_iter();
    list.filter(|project| project.folder || !project.group)
        .flat_map(|project| places(&project).collect::<Vec<_>>())
        .collect()
}

/// The folders of `project` and of its worktrees.
pub(super) fn places(project: &Project) -> impl Iterator<Item = PathBuf> {
    let worktrees = project.worktrees.iter().map(|worktree| &worktree.path);
    std::iter::once(&project.path)
        .chain(worktrees)
        .map(PathBuf::from)
}

/// This computer's name, as Linux (the only remote hosts) has it in `file`.
fn host_name(file: &Path) -> String {
    let name = std::fs::read_to_string(file).unwrap_or_default();
    match crate::adapter::clip(&name, HOST_NAME) {
        name if name.is_empty() => "this host".to_owned(),
        name => name,
    }
}

/// The project of the followed worktree `worktree` whose file `path` (the path rules of
/// `open_file`) the app shows.
fn place(projects: &Projects, worktree: &str, path: &str) -> io::Result<String> {
    projects.worktree(worktree)?;
    file::relative(path)?;
    let list = projects.list();
    let place = crate::projects::place(&list, worktree).map(|(project, _)| project);
    Ok(place.unwrap_or(worktree.to_owned()))
}

/// `text` when a server may see it: no NUL, at most [`CODE_TEXT_LIMIT`] UTF-16 units.
fn seen(text: String) -> Option<String> {
    let fits = text.encode_utf16().count() <= CODE_TEXT_LIMIT;
    (fits && !text.contains('\0')).then_some(text)
}

/// Whether `message` offers a server.
fn is_offer(message: &Control) -> bool {
    matches!(message, Control::CodeStatus { state, .. } if *state == CodeState::Offer)
}

/// Whether a project with these settings refuses every language.
fn is_refused(project: Option<&ProjectSettings>) -> bool {
    project.is_some_and(|project| project.code == Some(false))
}

/// The answers of a project with these settings for `languages`: each one's own, and whether the
/// one "allowed" from before 38.21d still stands for it (`code::line` says for which server). Its
/// folders are `places`: limited in all of them, or not said to be.
fn answers(
    project: Option<&ProjectSettings>,
    places: &[PathBuf],
    languages: &[Askable],
) -> Vec<CodeAnswer> {
    (languages.iter())
        .map(|language| CodeAnswer {
            allowed: project.and_then(|project| project.answer(&language.id)),
            before: language.before && project.is_some_and(|p| p.before(&language.id)),
            language: language.id.clone(),
            name: language.name.clone(),
            limited: language.limited && !places.iter().any(|p| language.unlimited.contains(p)),
        })
        .collect()
}

impl State {
    /// The servers' caches of the projects still followed and the plugins in use stay
    /// (38.21b2).
    pub(super) async fn keep_code_caches(&self) {
        let projects = self.projects.list().into_iter().map(|p| p.id).collect();
        let code = self.code.clone();
        // Waited for, so two never cross; an error is only that it did not end.
        let _ = tokio::task::spawn_blocking(move || code.keep_caches(&projects)).await;
    }

    /// A message of the servers': to every app, or to the session it is for while it is there.
    async fn code_out(self: &Arc<Self>, (to, message): crate::code::Out) {
        let Some(id) = to else {
            self.to_app(0, &message).await;
            // Apart: the statuses that follow never wait for the disk.
            if is_offer(&message) {
                let state = self.clone();
                tokio::spawn(async move { state.offered(&message).await });
            }
            return;
        };
        let session = self.apps.all().into_iter().find(|s| s.id == id);
        if let Some(session) = session {
            self.reply(&session, 0, &message);
        }
    }

    /// `code_open`: opened now, on the frame loop, so the session's edits that follow find it;
    /// answered with the file's server's status off it (a server is found, which may run its
    /// `--version`).
    pub(super) async fn code_open(
        self: &Arc<Self>,
        session: &Arc<Session>,
        (worktree, path): (String, String),
        text: String,
    ) {
        // A plugin's language and server are known once the plugins are read (31.2c).
        self.plugins_settled().await;
        let opened = tokio::task::block_in_place(|| {
            let error = |err: io::Error| {
                let message = err.to_string();
                Box::new(Control::Error { message })
            };
            let project = place(&self.projects, &worktree, &path).map_err(error)?;
            let settings = self.code.read(|| self.code_view());
            let place = (worktree.as_str(), project.as_str(), path.as_str());
            self.code.open(session.id, place, seen(text), &settings)
        });
        let opening = match opened {
            Ok(opening) => opening,
            Err(reply) => return self.reply(session, 0, &reply),
        };
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let login = state.users_path().await;
            state.code_change_tried().await;
            let reply = tokio::task::block_in_place(|| state.code.start(opening, login));
            state.reply(&session, 0, &reply);
            state.offered(&reply).await;
        });
    }

    /// Records in `plugins.json` the offer `status` makes, if it makes one (38.21d): made once
    /// for each language on this Mac. One that cannot be recorded is made again when the
    /// service next starts.
    async fn offered(&self, status: &Control) {
        let Control::CodeStatus {
            state: CodeState::Offer,
            language: Some(language),
            ..
        } = status
        else {
            return;
        };
        let Some((_, file, _)) = self.plugin_places() else {
            return;
        };
        let _changing = self.plugin_changes.lock().await;
        let recorded = tokio::task::block_in_place(|| store::offer(&file, language));
        if let Err(err) = recorded {
            eprintln!("hive: the offer of {language}'s server was not recorded: {err}");
        }
    }

    /// `restart_code_server`, off the frame loop. With no server there ("Check again"), the
    /// login `PATH` is asked for again: the user may have installed one, or what it needs.
    pub(super) fn code_restart(
        self: &Arc<Self>,
        session: &Arc<Session>,
        worktree: String,
        language: String,
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let login = match state.code.absent(&worktree, &language) {
                true => state.users_path_now().await,
                false => Default::default(),
            };
            let restarted =
                tokio::task::block_in_place(|| state.code.restart(&worktree, &language, login));
            if let Some(reply) = restarted {
                state.reply(&session, 0, &reply);
                state.offered(&reply).await;
            }
        });
    }

    /// `trust_project`: the answer for a language, or for the whole project, kept in the
    /// settings, which every app gets; the project's servers start or stop.
    pub(super) async fn trust_project(
        self: &Arc<Self>,
        session: &Session,
        (project, language): (String, Option<String>),
        allowed: bool,
    ) {
        let saved = tokio::task::block_in_place(|| {
            self.projects
                .followed(&project)
                .map_err(|err| err.to_string())?;
            // Those the project's one answer for every language is about; an old "allowed", once
            // changed (38.21e), is about none.
            let known = self.code.askable(&self.code_view()).into_iter();
            let known = known.filter(|l| allowed || (l.before && !self.code_changed()));
            let others: Vec<String> = known.map(|language| language.id).collect();
            self.settings
                .trust(&project, language.as_deref(), &others, allowed)
        });
        let reply = match saved {
            Ok(settings) => self.settings.message(settings),
            Err(message) => Control::SettingsFailed { message },
        };
        self.changed(session, &reply).await;
        if matches!(reply, Control::Settings { .. }) {
            self.code_settings();
        }
    }

    /// The settings changed: the servers follow (`hive::code::Manager::settings_changed`), off
    /// the frame loop (a server is found, which may run its `--version`), with the settings as
    /// they are then, so two changes in a row end on the last.
    pub(super) fn code_settings(self: &Arc<Self>) {
        let state = self.clone();
        tokio::spawn(async move {
            let login = crate::login_path::known().unwrap_or_default();
            let settings = state.code.read(|| state.code_view());
            tokio::task::block_in_place(|| state.code.settings_changed(&settings, login));
        });
    }

    /// `find_occurrences` `id` (30.2b), off the frame loop: answered unless the text moved past
    /// `seq` (`cancel_query` ends the server's request).
    pub(super) fn find_occurrences(
        self: &Arc<Self>,
        session: &Arc<Session>,
        (id, seq, at): (u64, u64, u32),
        (worktree, path): (String, String),
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let place = (worktree.as_str(), path.as_str());
            let found = state.code.occurrences((session.id, seq), place, at, id);
            if let Some(reply) = found.await {
                state.reply(&session, 0, &reply);
            }
        });
    }

    /// `outline` (30.4c): the file's symbols, asked of its server off the frame loop; answered
    /// by `symbols`, with why there are none when no server answers, unless `cancel_query`
    /// ended it.
    pub(super) fn outline(
        self: &Arc<Self>,
        session: &Arc<Session>,
        (id, seq): (u64, u64),
        (worktree, path): (String, String),
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let place = (worktree.as_str(), path.as_str());
            let asked = outline::ask(&state.code, (session.id, seq), place, id);
            if let Some(reply) = asked.await {
                state.reply(&session, 0, &reply);
            }
        });
    }

    /// `find_references` `id` (30.3), off the frame loop: the server's references in the
    /// worktree, else `symbol`'s whole-word text matches (`git grep`); nothing when the text
    /// moved past `seq` or it was cancelled (`cancel_query` kills the search too).
    pub(super) fn find_references(
        self: &Arc<Self>,
        session: &Arc<Session>,
        (id, seq, at): (u64, u64, u32),
        (worktree, path): (String, String),
        symbol: String,
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let place = (worktree.as_str(), path.as_str());
            let found = state.references(session.id, (id, seq, at), place, symbol);
            if let Some(reply) = found.await {
                state.reply(&session, 0, &reply);
            }
        });
    }

    /// [`State::find_references`]' answer, `None` when it is not answered.
    async fn references(
        &self,
        session: u64,
        (id, seq, at): (u64, u64, u32),
        (worktree, path): (&str, &str),
        symbol: String,
    ) -> Option<Control> {
        let answer = |files, source, truncated, error| {
            let (files, truncated) = references::within_budget(files, truncated);
            Control::References {
                id,
                symbol: symbol.clone(),
                files,
                source,
                truncated,
                error,
            }
        };
        // Checked once, for either answer.
        if let Err(err) = references::check_symbol(&symbol) {
            return Some(answer(
                Vec::new(),
                CodeSource::Text,
                false,
                Some(err.to_string()),
            ));
        }
        let located =
            self.code
                .locate((session, seq), (worktree, path), (at, id), Kind::References);
        let (files, source, truncated, error) = match located.await? {
            // A panel waits for it: never left without an answer.
            Located::Outdated => {
                let outdated = Some(references::OUTDATED.to_owned());
                (Vec::new(), CodeSource::Server, false, outdated)
            }
            Located::Server(locations, truncated) => {
                let buffer = |path: &str| self.code.buffer(worktree, path);
                let files = tokio::task::block_in_place(|| {
                    references::reference_files(Path::new(worktree), &locations, buffer)
                });
                (files, CodeSource::Server, truncated, None)
            }
            Located::NoServer => {
                let search = async {
                    let (dir, plain) =
                        tokio::task::block_in_place(|| self.projects.tree(worktree))?;
                    references::text_matches(&dir, plain.as_deref(), &symbol).await
                };
                match self.code.run_query((session, id), search).await? {
                    Ok((files, truncated)) => (files, CodeSource::Text, truncated, None),
                    Err(err) => (Vec::new(), CodeSource::Text, false, Some(err.to_string())),
                }
            }
        };
        Some(answer(files, source, truncated, error))
    }

    /// `find_definition` `id` (30.3), off the frame loop: the server's definitions, none
    /// without one; nothing when the text moved past `seq` or it was cancelled. The files it
    /// names outside the worktree become the session's to open (Q5).
    pub(super) fn find_definition(
        self: &Arc<Self>,
        session: &Arc<Session>,
        (id, seq, at): (u64, u64, u32),
        (worktree, path): (String, String),
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let place = (worktree.as_str(), path.as_str());
            if let Some(reply) = state.definition(session.id, (id, seq, at), place).await {
                state.reply(&session, 0, &reply);
            }
        });
    }

    /// [`State::find_definition`]'s answer, `None` when it is not answered.
    async fn definition(
        &self,
        session: u64,
        (id, seq, at): (u64, u64, u32),
        (worktree, path): (&str, &str),
    ) -> Option<Control> {
        let located =
            self.code
                .locate((session, seq), (worktree, path), (at, id), Kind::Definition);
        let locations = match located.await? {
            // No panel waits for it: an answer about another text is none.
            Located::Outdated => return None,
            Located::NoServer => Vec::new(),
            Located::Server(locations, _) => {
                let (found, named) = tokio::task::block_in_place(|| {
                    references::definitions(Path::new(worktree), &locations)
                });
                self.code.name(session, named);
                found
            }
        };
        Some(Control::Definition { id, locations })
    }

    /// `open_file` of an absolute `path` (30.3, Q5), off the frame loop: read-only, and only a
    /// file a definition named to this session (never a teammate's: they ask none), resolved
    /// again as it was named.
    pub(super) fn open_external(
        self: &Arc<Self>,
        session: &Arc<Session>,
        worktree: String,
        path: String,
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let named = session.owner() && state.code.named(session.id, Path::new(&path));
            let read = if named {
                tokio::task::block_in_place(|| file::read_external(Path::new(&path)))
            } else {
                Err(io::Error::other(
                    "not a definition a language server named in this app",
                ))
            };
            state.reply(&session, 0, &file::external(worktree, path, read));
        });
    }

    /// `list_code_servers`, off the frame loop (each server found runs its `--version`).
    pub(super) fn list_code_servers(self: &Arc<Self>, session: &Arc<Session>) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let login = state.users_path().await;
            let (settings, _) = state.settings.get();
            let plugins = state.plugin_servers();
            let path = discover::search_path(Some(login));
            let languages = state.code.languages();
            let path = languages.reach(None, &path, home().as_deref());
            let servers =
                tokio::task::block_in_place(|| languages.list(&settings.code, &plugins, &path));
            state.reply(&session, 0, &Control::CodeServers { servers });
        });
    }

    /// `list_code_languages` (38.21d), off the frame loop: what the palette can install, and
    /// each project's answers. On a remote service nothing can be installed.
    pub(super) fn list_code_languages(self: &Arc<Self>, session: &Arc<Session>) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let path = discover::search_path(Some(state.users_path().await));
            state.code_change_tried().await;
            let settings = state.code_view();
            let reply = tokio::task::block_in_place(|| {
                let languages = state.code.askable(&settings);
                // A group's files are its repositories', which are projects of their own.
                let projects = state.projects.list().into_iter();
                let projects = projects.filter(|project| project.folder || !project.group);
                let projects = projects.map(|project| CodeProject {
                    refused: is_refused(settings.projects.get(&project.id)),
                    languages: {
                        let places: Vec<PathBuf> = places(&project).collect();
                        answers(settings.projects.get(&project.id), &places, &languages)
                    },
                    id: project.id,
                    name: project.name,
                });
                Control::CodeLanguages {
                    available: state.code.available(&settings, &path),
                    projects: projects.collect(),
                }
            });
            state.reply(&session, 0, &reply);
        });
    }

    /// `complete` `id` (31.5), off the frame loop: answered unless the text moved past `seq` or
    /// it was cancelled (`cancel_query` ends the server's request).
    pub(super) fn complete(
        self: &Arc<Self>,
        session: &Arc<Session>,
        (id, seq, at): (u64, u64, u32),
        (worktree, path): (String, String),
        explicit: bool,
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let place = (worktree.as_str(), path.as_str());
            let asked = state
                .code
                .complete((session.id, seq), place, (at, id), explicit);
            if let Some(reply) = asked.await {
                state.reply(&session, 0, &reply);
            }
        });
    }

    /// `resolve_completion` `id` (31.5), off the frame loop: answered unless the text moved past
    /// `seq` or it was cancelled.
    pub(super) fn resolve_completion(
        self: &Arc<Self>,
        session: &Arc<Session>,
        (id, seq): (u64, u64),
        (worktree, path): (String, String),
        item: (u64, u32),
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let place = (worktree.as_str(), path.as_str());
            let asked = state
                .code
                .resolve_completion((session.id, seq), place, item, id);
            if let Some(reply) = asked.await {
                state.reply(&session, 0, &reply);
            }
        });
    }

    /// `hover` (30.4a), off the frame loop: always answered, empty when there is nothing to
    /// show.
    pub(super) fn hover(
        self: &Arc<Self>,
        session: &Arc<Session>,
        id: u64,
        (worktree, path): (String, String),
        seq: u64,
        at: u32,
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let place = (worktree.as_str(), path.as_str());
            let (markdown, range) = state.code.hover((session.id, seq), place, at, id).await;
            let reply = Control::HoverInfo {
                id,
                markdown,
                range,
            };
            state.reply(&session, 0, &reply);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_buffer_is_handed_on_up_to_its_limit_in_utf16_units_without_a_nul() {
        let most = "x".repeat(CODE_TEXT_LIMIT);
        assert_eq!(seen(most.clone()).map(|t| t.len()), Some(CODE_TEXT_LIMIT));
        assert_eq!(seen(most + "x"), None);
        // Two bytes a unit: 2 MiB of bytes, handed on.
        let wide = "é".repeat(CODE_TEXT_LIMIT);
        assert_eq!(wide.len(), 2 * CODE_TEXT_LIMIT);
        assert_eq!(seen(wide.clone()), Some(wide));
        // Two units a character: counted as two.
        let emoji = "😀".repeat(CODE_TEXT_LIMIT / 2);
        assert_eq!(seen(emoji.clone()), Some(emoji.clone()));
        assert_eq!(seen(emoji + "x"), None);
        assert_eq!(seen("a\0b".into()), None);
        assert_eq!(seen(String::new()), Some(String::new()));
    }

    /// What the servers' worktrees are watched and limited by: only those followed have files, and
    /// a remote service has no copy of any server.
    #[test]
    fn the_servers_host_knows_the_followed_worktrees_alone() {
        let dir = tempfile::tempdir().unwrap();
        let state = super::super::test_state(&dir.path().join("hive"));
        let host = host(&state, dir.path().join("cache"), true);
        assert!(host.sandbox.is_none() && host.remote.is_some());
        assert_eq!((host.folders)(), Vec::<PathBuf>::new());
        assert!(!(host.carried)("typescript"));
        assert_eq!(
            (host.stored)("typescript").err(),
            Some(NoCopy::NotInstalled)
        );
        let shop = crate::paths::canonical(dir.path()).unwrap().join("shop");
        std::fs::create_dir(&shop).unwrap();
        let name = shop.to_string_lossy().into_owned();
        assert!((host.tree)(&name).is_err());
        state.projects.add(&name).unwrap();
        assert_eq!((host.tree)(&name).unwrap().0, shop);
        assert!((host.folders)().contains(&shop));
        // The service ended.
        drop(state);
        let gone = (host.tree)(&name).unwrap_err();
        assert_eq!(gone.kind(), io::ErrorKind::NotConnected);
        let gone = (host.stored)("typescript").err();
        assert_eq!(gone, Some(NoCopy::NotInstalled));
        assert_eq!((host.folders)(), Vec::<PathBuf>::new());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_files_diagnostics_go_to_its_session_alone_and_statuses_to_every_app() {
        let dir = tempfile::tempdir().unwrap();
        let state = super::super::test_state(dir.path());
        let (one, mut one_rx, _) = super::super::test_app(&state, None);
        let (_two, mut two_rx, _) = super::super::test_app(&state, None);
        let got = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<hive_protocol::Frame>| {
            let frame = rx.try_recv().ok()?;
            serde_json::from_slice::<Control>(&frame.payload).ok()
        };
        let diagnostics = Control::CodeDiagnostics {
            worktree: "/w".into(),
            path: "a.rs".into(),
            seq: 2,
            items: Vec::new(),
            hidden: None,
        };
        state.code_out((Some(one.id), diagnostics.clone())).await;
        assert_eq!(got(&mut one_rx), Some(diagnostics.clone()));
        assert_eq!(got(&mut two_rx), None);
        // A session gone gets nothing, nor does anyone else.
        state.code_out((Some(one.id + 100), diagnostics)).await;
        assert_eq!((got(&mut one_rx), got(&mut two_rx)), (None, None));
        let log = Control::CodeLog {
            worktree: "/w".into(),
            language: "rust".into(),
            text: String::new(),
        };
        state.code_out((None, log.clone())).await;
        assert_eq!(got(&mut one_rx), Some(log.clone()));
        assert_eq!(got(&mut two_rx), Some(log));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_servers_are_driven_once_until_they_are_shut_down() {
        let dir = tempfile::tempdir().unwrap();
        let state = super::super::test_state(dir.path());
        let taken = state.code_driver.lock().unwrap().take();
        // Taken already: nothing to drive.
        drive(state.clone()).await;
        *state.code_driver.lock().unwrap() = taken;
        let driving = tokio::spawn(drive(state.clone()));
        tokio::task::yield_now().await;
        state.code.shutdown().await;
        let ended = tokio::time::timeout(std::time::Duration::from_secs(10), driving).await;
        assert!(ended.is_ok_and(|done| done.is_ok()));
        assert!(state.code_driver.lock().unwrap().is_none());
    }

    /// The `state` of Rust's server in `/w`, with nothing more to say.
    fn rust(state: CodeState) -> Control {
        Control::CodeStatus {
            worktree: "/w".into(),
            project: "/w".into(),
            path: None,
            language: Some("rust".into()),
            state,
            message: None,
            progress: None,
            help: None,
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_offer_told_is_recorded_where_there_are_plugins_and_never_over_a_broken_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("plugins.json");
        let mut state = super::super::test_state(dir.path());
        state.offered(&rust(CodeState::Ready)).await;
        assert!(!file.exists());
        // Told to every app: recorded, and what comes next never waits for it (a change of the
        // plugins is on its way).
        let changing = state.plugin_changes.lock().await;
        let told = state.code_out((None, rust(CodeState::Offer)));
        let told = tokio::time::timeout(std::time::Duration::from_secs(10), told).await;
        assert_eq!(told, Ok(()));
        assert!(!file.exists());
        drop(changing);
        let offered = || store::Installed::load(&file).0.offered;
        for _ in 0..1000 {
            if !offered().is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert_eq!(offered().into_iter().collect::<Vec<_>>(), ["rust"]);
        // A file that cannot be used stays as it is.
        std::fs::write(&file, "{").unwrap();
        state.offered(&rust(CodeState::Offer)).await;
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{");
        // A remote service has none.
        std::fs::remove_file(&file).unwrap();
        Arc::get_mut(&mut state).unwrap().plugins_dir = None;
        state.offered(&rust(CodeState::Offer)).await;
        assert!(!file.exists());
    }

    #[test]
    fn a_host_is_named_as_linux_names_it_clean_and_short_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("hostname");
        assert_eq!(host_name(&file), "this host");
        for (written, name) in [
            ("devbox\n", "devbox"),
            ("\n", "this host"),
            ("a\u{202e}b", "ab"),
        ] {
            std::fs::write(&file, written).unwrap();
            assert_eq!(host_name(&file), name, "{written:?}");
        }
        std::fs::write(&file, "x".repeat(300)).unwrap();
        assert!(host_name(&file).chars().count() <= HOST_NAME);
    }

    #[test]
    fn a_projects_answers_are_its_own_then_the_one_from_before_and_a_refusal_wins() {
        let askable = |id: &str, before| Askable {
            id: id.into(),
            name: id.to_uppercase(),
            before,
            limited: before,
            unlimited: [PathBuf::from("/shop/failed")].into(),
        };
        let languages = [askable("rust", true), askable("zig", false)];
        let of = |project: Option<&ProjectSettings>| {
            let answers = answers(project, &[], &languages);
            assert_eq!((&*answers[0].language, &*answers[0].name), ("rust", "RUST"));
            let of = |answer: &CodeAnswer| (answer.allowed, answer.before);
            (of(&answers[0]), of(&answers[1]))
        };
        let (yes, no) = ((Some(true), false), (Some(false), false));
        let (none, before) = ((None, false), (None, true));
        assert_eq!(of(None), (none, none));
        // Limited, but where that failed in one of the project's folders.
        let limited = |places: &[&str]| {
            let places: Vec<PathBuf> = places.iter().map(PathBuf::from).collect();
            let answers = answers(None, &places, &languages);
            (answers[0].limited, answers[1].limited)
        };
        assert_eq!(limited(&["/shop", "/shop/other"]), (true, false));
        assert_eq!(limited(&["/shop", "/shop/failed"]), (false, false));
        let mut project = ProjectSettings::default();
        assert_eq!(of(Some(&project)), (none, none));
        assert!(!is_refused(Some(&project)) && !is_refused(None));
        project.code = Some(true);
        // Told apart from an explicit yes: it stands for the user's own server alone.
        assert_eq!(of(Some(&project)), (before, none));
        project.code_languages.insert("zig".into(), true.into());
        project.code_languages.insert("rust".into(), false.into());
        assert_eq!(of(Some(&project)), (no, yes));
        project.code = Some(false);
        assert_eq!(of(Some(&project)), (no, no));
        assert!(is_refused(Some(&project)));
    }
}

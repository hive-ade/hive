//! Archived worktrees and what tells which to remove (38.13), answered to the owner's apps only: a
//! teammate's requests are refused, and none of these messages is ever theirs (`roles`).

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::Arc;

use hive_protocol::Control;

use super::{Session, State};
use crate::archive::{Ask, Back, Look, Session as Last};
use crate::disk_use::{self, Bounds, IDLE_MS, Used};
use crate::{git, hook, procs};

/// What the last Claude session of a worktree is called when it has no title.
const UNTITLED: &str = "a Claude session";

impl State {
    /// Every archived worktree, as the apps show them.
    fn archived(&self) -> Control {
        let (archives, error) = self.archives.list();
        Control::Archives { archives, error }
    }

    /// Answers `list_archives` off the frame loop.
    pub(super) fn list_archives(self: &Arc<Self>, session: &Arc<Session>) {
        let state = self.clone();
        self.projects(session, move |_| state.archived());
    }

    /// The last Claude session of the worktree `path`, and when it was last used. Reads the
    /// sessions' logs.
    fn last_session(&self, path: &str) -> Option<Last> {
        let projects = self.projects.list();
        let (listed, ..) = (self.accounts_sessions(None)).list(&projects, &Default::default());
        // The most recent first.
        let last = listed.into_iter().find(|found| found.worktree == path)?;
        Some(Last {
            id: last.id,
            title: last.title.unwrap_or_else(|| UNTITLED.to_owned()),
        })
    }

    /// Answers `plan_archive` off the frame loop.
    pub(super) fn plan_archive(self: &Arc<Self>, session: &Arc<Session>, path: String) {
        let state = self.clone();
        self.projects(session, move |projects| {
            let looked = (projects.archivable(&path)).and_then(|root| {
                let (root, at) = (Path::new(&root), Path::new(&path));
                state.archives.look(root, at)
            });
            let error = looked.as_ref().err().map(io::Error::to_string);
            let last = error.is_none().then(|| state.last_session(&path)).flatten();
            let Look {
                changed,
                branch,
                not_kept,
                more,
                notes,
                token,
            } = looked.unwrap_or_default();
            Control::ArchivePlan {
                path,
                changed,
                branch,
                session: last.map(|last| last.title),
                not_kept,
                more,
                notes,
                token,
                error,
            }
        });
    }

    /// Answers `archive_worktree`: a removal, once all of the worktree is saved.
    pub(super) fn archive_worktree(
        self: &Arc<Self>,
        session: &Arc<Session>,
        path: String,
        token: String,
        force: bool,
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            // As `change_worktrees_going`: its closed terminals end first (36.20).
            if tokio::task::block_in_place(|| state.projects.archivable(&path)).is_ok() {
                state.end_held_in(std::slice::from_ref(&path)).await;
            }
            let last = tokio::task::block_in_place(|| state.last_session(&path));
            let _turn = state.changing.lock().await;
            let archiving = state.clone();
            let archive = move |projects: &crate::projects::Projects| {
                let gone = projects.archive_worktree(
                    &path,
                    force,
                    procs::Source::System,
                    |root, remove| {
                        let ask = Ask {
                            root: Path::new(root),
                            path: Path::new(&path),
                            token: &token,
                            session: last.as_ref(),
                            now_ms: hook::now_ms(),
                        };
                        let script = || match archiving.archive(root, &path) {
                            Err(err) if !force => Err(err),
                            _ => Ok(()),
                        };
                        archiving.archives.archive(ask, script, remove)
                    },
                );
                match gone {
                    Ok(project) => {
                        archiving.worktree_gone(&project.id, &path);
                        Control::WorktreeRemoved { project, path }
                    }
                    Err(err) => Control::RemoveWorktreeFailed {
                        path,
                        message: err.to_string(),
                    },
                }
            };
            state.answer(&session, archive).await;
            // One that failed may be kept too.
            state.answer(&session, |_| state.archived()).await;
        });
    }

    /// Hive's own records of the worktree `path` of `project`, which was removed, go.
    pub(super) fn worktree_gone(&self, project: &str, path: &str) {
        let gone = [path.to_owned()];
        (self.provenance).worktree_removed(project, path, hook::now_ms());
        self.forget_seen(&gone);
        self.forget_comments(&gone);
        self.forget_notes(&gone);
        self.snapshots.forget(&gone);
    }

    /// Answers `plan_archive_restore` off the frame loop.
    pub(super) fn plan_archive_restore(self: &Arc<Self>, session: &Arc<Session>, id: u64) {
        let state = self.clone();
        self.projects(session, move |projects| {
            let planned = state.archives.project(id).and_then(|project| {
                projects.followed(&project)?;
                state.archives.plan(id, Path::new(&project))
            });
            let error = planned.as_ref().err().map(io::Error::to_string);
            let Back {
                path,
                branch,
                resume,
                notes,
            } = planned.unwrap_or_default();
            Control::ArchiveRestorePlan {
                id,
                path,
                branch,
                resume,
                notes,
                error,
            }
        });
    }

    /// Answers `restore_archive`.
    pub(super) fn restore_archive(
        self: &Arc<Self>,
        session: &Arc<Session>,
        id: u64,
        (path, branch): (String, Option<String>),
    ) {
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let _turn = state.changing.lock().await;
            let restoring = state.clone();
            let restore = move |projects: &crate::projects::Projects| {
                let archives = &restoring.archives;
                let restored = archives.project(id).and_then(|project| {
                    projects.with_worktree(&project, |root| {
                        let to = (path.as_str(), branch.as_deref());
                        archives.restore(id, root, to, hook::now_ms())
                    })
                });
                match restored {
                    Ok((project, notes)) => Control::WorktreeCreated {
                        project,
                        path,
                        notes,
                    },
                    Err(err) => Control::ArchiveFailed {
                        id,
                        message: err.to_string(),
                    },
                }
            };
            state.answer(&session, restore).await;
            state.answer(&session, |_| state.archived()).await;
        });
    }

    /// Answers `delete_archive`.
    pub(super) fn delete_archive(self: &Arc<Self>, session: &Arc<Session>, id: u64) {
        let state = self.clone();
        self.projects(session, move |_| match state.archives.delete(id) {
            Ok(()) => state.archived(),
            Err(err) => Control::ArchiveFailed {
                id,
                message: err.to_string(),
            },
        });
    }

    /// Sends `session` the `worktree_use` of each linked worktree of `project`, one after the
    /// other, for one app at a time whoever asks, until it asks no more ([`Session::measures`]).
    pub(super) fn measure_worktrees(self: &Arc<Self>, session: &Arc<Session>, project: String) {
        let turn = session.measures.next();
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let _one = state.measuring.lock().await;
            let asked = || session.measures.latest(turn);
            let (paths, sessions) = tokio::task::block_in_place(|| {
                let followed = asked().then(|| state.projects.followed(&project).ok());
                let Some(project) = followed.flatten() else {
                    return Default::default();
                };
                let mut sessions: HashMap<String, u64> = HashMap::new();
                let all = state.accounts_sessions(None);
                let projects = [project];
                for found in all.list(&projects, &Default::default()).0 {
                    let last = sessions.entry(found.worktree).or_default();
                    *last = found.updated_ms.max(*last);
                }
                let [project] = projects;
                let linked = project.worktrees.into_iter().filter(|wt| !wt.main);
                (linked.map(|wt| wt.path).collect::<Vec<_>>(), sessions)
            });
            for path in paths {
                let talked = sessions.get(&path).copied().unwrap_or_default();
                let measured = tokio::task::block_in_place(|| {
                    let used =
                        disk_use::measure(Path::new(&path), Bounds::default(), &|| !asked())?;
                    Some(state.used(path, &used, talked, hook::now_ms()))
                });
                // Asked no more: the others are not either.
                let Some(reply) = measured.filter(|_| asked()) else {
                    break;
                };
                state.reply(&session, 0, &reply);
            }
        });
    }

    /// The `worktree_use` of `path`, whose files are `used` and whose last Claude session was
    /// heard of at `talked`.
    fn used(&self, path: String, used: &Used, talked: u64, now_ms: u64) -> Control {
        // Git notes there each time the worktree's `HEAD` moves.
        let log = [
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "logs/HEAD",
        ];
        let moved = git::output(Path::new(&path), &log, &[0]).ok();
        let moved = moved.and_then(|out| {
            let log = git::os_string(out.trim_ascii_end());
            std::fs::metadata(log).ok()
        });
        let moved = moved.map_or(0, |meta| disk_use::changed_ms(&meta));
        // A file may be dated in the future.
        let last_use_ms = used.changed_ms.max(talked).max(moved).min(now_ms);
        let idle = !used.partial
            && now_ms - last_use_ms >= IDLE_MS
            && procs::inside(self.procs(), Path::new(&path)).is_empty();
        Control::WorktreeUse {
            path,
            bytes: used.bytes,
            partial: used.partial,
            last_use_ms,
            idle,
        }
    }
}

#[cfg(unix)]
#[cfg(test)]
mod tests {
    use std::time::Duration;

    use hive_protocol::{Archive, Frame};
    use tokio::sync::mpsc::UnboundedReceiver;

    use super::*;
    use crate::health::tests::{commit, run};
    use crate::sessions;

    const DAY: u64 = 86_400_000;

    struct Setup {
        state: Arc<State>,
        session: Arc<Session>,
        rx: UnboundedReceiver<Frame>,
        /// The project's main worktree and its worktree `w`.
        root: String,
        path: String,
        dirs: (tempfile::TempDir, tempfile::TempDir),
    }

    impl Setup {
        fn new() -> Self {
            let dirs = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            let state = super::super::test_state(dirs.0.path());
            let root = crate::paths::canonical(dirs.1.path()).unwrap();
            run(&root, &["init", "-q", "-b", "main"]);
            commit(&root, "a");
            let path = root.join(".claude/worktrees/w").display().to_string();
            run(&root, &["worktree", "add", "-q", "-b", "w", &path]);
            let root = root.display().to_string();
            state.projects.add(&root).unwrap();
            let (session, rx, _) = super::super::test_app(&state, None);
            Self {
                state,
                session,
                rx,
                root,
                path,
                dirs,
            }
        }

        /// Writes the log of the session `id` in the worktree, with `lines` after its first.
        fn talked(&self, id: &str, lines: &[serde_json::Value]) {
            let logs = self.dirs.0.path().join("claude-projects");
            let logs = logs.join(sessions::normalized(&self.path));
            std::fs::create_dir_all(&logs).unwrap();
            let first = serde_json::json!({
                "type": "user", "cwd": self.path, "message": {"content": "hi"}
            });
            let lines = std::iter::once(&first).chain(lines);
            let text: String = lines.map(|line| format!("{line}\n")).collect();
            std::fs::write(logs.join(format!("{id}.jsonl")), text).unwrap();
        }

        /// The next message queued for the app, at most 20 s from now.
        async fn next(&mut self) -> Control {
            let frame = tokio::time::timeout(Duration::from_secs(20), self.rx.recv()).await;
            frame.unwrap().unwrap().to_control().unwrap()
        }

        async fn listed(&mut self) -> Vec<Archive> {
            match self.next().await {
                Control::Archives {
                    archives,
                    error: None,
                } => archives,
                other => panic!("{other:?}"),
            }
        }

        /// The token, the session's title and the error of the worktree's plan.
        async fn plan(&mut self) -> (String, Option<String>, Option<String>) {
            self.state.plan_archive(&self.session, self.path.clone());
            match self.next().await {
                Control::ArchivePlan {
                    token,
                    session,
                    error,
                    ..
                } => (token, session, error),
                other => panic!("{other:?}"),
            }
        }

        fn archive(&self, token: &str, force: bool) {
            let path = self.path.clone();
            (self.state).archive_worktree(&self.session, path, token.into(), force);
        }

        async fn back(&mut self, id: u64) -> Back {
            self.state.plan_archive_restore(&self.session, id);
            match self.next().await {
                Control::ArchiveRestorePlan {
                    path,
                    branch,
                    resume,
                    notes,
                    error: None,
                    ..
                } => Back {
                    path,
                    branch,
                    resume,
                    notes,
                },
                other => panic!("{other:?}"),
            }
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_worktree_is_archived_listed_brought_back_and_its_archive_deleted() {
        let mut s = Setup::new();
        std::fs::write(Path::new(&s.path).join("new"), "n").unwrap();
        s.talked("s-1", &[]);
        let (token, session, error) = s.plan().await;
        assert_eq!((session.is_some(), error), (true, None));
        s.archive(&token, false);
        match s.next().await {
            Control::WorktreeRemoved { project, path } => {
                assert_eq!((project.worktrees.len(), &path), (1, &s.path));
            }
            other => panic!("{other:?}"),
        }
        assert!(!Path::new(&s.path).exists());
        let archives = s.listed().await;
        let [archive] = archives.as_slice() else {
            panic!("{archives:?}");
        };
        assert_eq!((archive.name.as_str(), archive.changed), ("w", 1));
        assert_eq!(archive.session, session);
        let id = archive.id;
        s.state.list_archives(&s.session);
        assert_eq!(s.listed().await, archives);
        let back = s.back(id).await;
        assert_eq!(back.resume.as_deref(), Some("s-1"));
        // Not as it would come back: nothing is made.
        let to = (back.path.clone(), None);
        s.state.restore_archive(&s.session, id, to);
        let failed = s.next().await;
        assert!(
            matches!(&failed, Control::ArchiveFailed { id: of, .. } if *of == id),
            "{failed:?}"
        );
        assert_eq!(s.listed().await, archives);
        assert!(!Path::new(&s.path).exists());
        let to = (back.path, back.branch);
        s.state.restore_archive(&s.session, id, to);
        match s.next().await {
            Control::WorktreeCreated { project, path, .. } => {
                assert_eq!((project.worktrees.len(), &path), (2, &s.path));
            }
            other => panic!("{other:?}"),
        }
        assert!(Path::new(&s.path).join("new").exists());
        assert!(s.listed().await[0].restored_ms.is_some());
        s.state.delete_archive(&s.session, id);
        assert_eq!(s.listed().await, []);
        // Already gone: as the user wants it.
        s.state.delete_archive(&s.session, id);
        assert_eq!(s.listed().await, []);
        s.state.plan_archive_restore(&s.session, id);
        let gone = s.next().await;
        assert!(
            matches!(gone, Control::ArchiveRestorePlan { error: Some(_), .. }),
            "{gone:?}"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn what_may_not_be_archived_is_refused_with_why() {
        let mut s = Setup::new();
        let (token, session, _) = s.plan().await;
        // No session was ever there.
        assert_eq!(session, None);
        // What is lost is not what the user saw.
        std::fs::write(Path::new(&s.path).join(".gitignore"), "new").unwrap();
        std::fs::write(Path::new(&s.path).join("new"), "n").unwrap();
        s.archive(&token, false);
        let failed = s.next().await;
        assert!(
            matches!(&failed, Control::RemoveWorktreeFailed { path, .. } if *path == s.path),
            "{failed:?}"
        );
        assert_eq!(s.listed().await, []);
        assert!(Path::new(&s.path).join("new").exists());
        // The main worktree, of which nothing else is told.
        s.path = s.root.clone();
        let (token, session, error) = s.plan().await;
        assert_eq!((token.as_str(), session), ("", None));
        assert!(error.is_some());
        s.archive("", true);
        let failed = s.next().await;
        assert!(
            matches!(failed, Control::RemoveWorktreeFailed { .. }),
            "{failed:?}"
        );
        assert!(Path::new(&s.root).join("a").exists());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_failed_archive_script_keeps_the_worktree_unless_forced() {
        let mut s = Setup::new();
        let mut settings = crate::settings::new_install();
        let scripts = hive_protocol::ProjectScripts {
            archive: Some("echo refused; exit 4".into()),
            ..Default::default()
        };
        let project = hive_protocol::ProjectSettings {
            scripts,
            ..Default::default()
        };
        settings.projects.insert(s.root.clone(), project);
        s.state.settings.set(settings).unwrap();
        let (token, ..) = s.plan().await;
        s.archive(&token, false);
        match s.next().await {
            Control::RemoveWorktreeFailed { message, .. } => {
                assert!(message.contains("refused"), "{message}");
            }
            other => panic!("{other:?}"),
        }
        assert!(Path::new(&s.path).exists());
        s.listed().await;
        let (token, ..) = s.plan().await;
        s.archive(&token, true);
        let gone = s.next().await;
        assert!(matches!(gone, Control::WorktreeRemoved { .. }), "{gone:?}");
        assert!(!Path::new(&s.path).exists());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_linked_worktrees_are_measured_until_nobody_asks() {
        let mut s = Setup::new();
        s.talked("s-1", &[]);
        std::fs::write(Path::new(&s.path).join("big"), vec![1; 300_000]).unwrap();
        s.state
            .measure_worktrees(&s.session, "/not/followed".into());
        s.state.measure_worktrees(&s.session, s.root.clone());
        match s.next().await {
            Control::WorktreeUse {
                path,
                bytes,
                partial,
                last_use_ms,
                idle,
            } => {
                assert_eq!((path, partial, idle), (s.path.clone(), false, false));
                assert!(bytes >= 300_000, "{bytes}");
                assert!(hook::now_ms() - last_use_ms < DAY, "{last_use_ms}");
            }
            other => panic!("{other:?}"),
        }
        // Asked and taken back while another is measured: nothing comes.
        let one = s.state.measuring.lock().await;
        s.state.measure_worktrees(&s.session, s.root.clone());
        s.session.measures.next();
        drop(one);
        s.state.list_archives(&s.session);
        assert_eq!(s.listed().await, []);
        let _done = s.state.measuring.lock().await;
        assert!(s.rx.try_recv().is_err());
    }

    /// Whether the worktree is idle `days` after now, and when it was last used, counted from now.
    fn idle(s: &Setup, used: &Used, talked: u64, days: u64) -> (bool, u64) {
        let now = hook::now_ms() + days * DAY;
        match s.state.used(s.path.clone(), used, talked, now) {
            Control::WorktreeUse {
                last_use_ms, idle, ..
            } => (idle, now.saturating_sub(last_use_ms) / DAY),
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn a_worktree_is_idle_after_a_week_without_files_commits_or_sessions() {
        let s = Setup::new();
        let now = hook::now_ms();
        let used = |changed_ms, partial| Used {
            bytes: 1,
            partial,
            changed_ms,
        };
        // Git noted its commit when it was made, now.
        assert_eq!(idle(&s, &used(0, false), 0, 6), (false, 6));
        assert_eq!(idle(&s, &used(0, false), 0, 8), (true, 8));
        assert_eq!(idle(&s, &used(now + 5 * DAY, false), 0, 8), (false, 3));
        assert_eq!(idle(&s, &used(0, false), now + 5 * DAY, 8), (false, 3));
        // Not all of it was looked at.
        assert_eq!(idle(&s, &used(0, true), 0, 8), (false, 8));
        // A file dated in the future was used now.
        assert_eq!(idle(&s, &used(u64::MAX, false), 0, 8), (false, 0));
        // Something runs in it.
        let proc = s.dirs.0.path().join("procs/42");
        std::fs::create_dir_all(&proc).unwrap();
        std::fs::write(proc.join("stat"), "42 (fish) S 1 42 42 0").unwrap();
        std::fs::write(proc.join("cmdline"), "fish\0").unwrap();
        std::os::unix::fs::symlink(&s.path, proc.join("cwd")).unwrap();
        assert_eq!(idle(&s, &used(0, false), 0, 8), (false, 8));
    }
}

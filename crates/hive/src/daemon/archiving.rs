//! Archived worktrees and what tells which to remove (38.13), answered to the owner's apps only: a
//! teammate's requests are refused, and none of these messages is ever theirs (`roles`).

use std::io;
use std::path::Path;
use std::sync::Arc;

use hive_protocol::{ArchiveRisk, Control, Project};

use super::{Session, State};
use crate::archive::{Ask, Back, Look, Session as Last};
use crate::disk_use::{self, Bounds, IDLE_MS, Used};
use crate::projects::{risk, risky};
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

    /// The last Claude session of the worktree `path`. Reads the sessions' logs.
    fn last_session(&self, path: &str) -> Option<Last> {
        let projects = self.projects.list();
        let last = self.accounts_sessions(None).last(&projects, path)?;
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
        accepted: Vec<ArchiveRisk>,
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
                    accepted.contains(&ArchiveRisk::Running),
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
                            Err(err) if !accepted.contains(&ArchiveRisk::Script) => {
                                Err(risky(ArchiveRisk::Script, err))
                            }
                            _ => Ok(()),
                        };
                        archiving.archives.archive(ask, &script, remove)
                    },
                );
                match gone {
                    Ok(project) => {
                        archiving.worktree_gone(&project.id, &path);
                        Control::WorktreeRemoved { project, path }
                    }
                    Err(err) => Control::ArchiveWorktreeFailed {
                        path,
                        message: err.to_string(),
                        risk: risk(&err),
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
        let app = session.clone();
        self.projects(session, move |_| {
            let deleted = state.archives.delete(id);
            let message = match deleted {
                Ok(None) => return state.archived(),
                Ok(Some(stays)) => {
                    // Gone from the list; what stays of it is said there.
                    state.reply(&app, 0, &state.archived());
                    format!("The archive is deleted. {stays}")
                }
                Err(err) => err.to_string(),
            };
            Control::ArchiveFailed { id, message }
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
            let followed = tokio::task::block_in_place(|| {
                asked().then(|| state.projects.followed(&project).ok())
            });
            let projects = Vec::from_iter(followed.flatten());
            let all = projects.iter().flat_map(|project| &project.worktrees);
            for worktree in all.filter(|worktree| !worktree.main) {
                let measured = tokio::task::block_in_place(|| {
                    state.measured(&projects, &worktree.path, &asked)
                });
                (measured.iter()).for_each(|reply| state.reply(&session, 0, reply));
            }
        });
    }

    /// The `worktree_use` of the worktree `path` of `projects`; nothing once it is not `asked` for.
    fn measured(
        &self,
        projects: &[Project],
        path: &str,
        asked: &dyn Fn() -> bool,
    ) -> Option<Control> {
        let used = disk_use::measure(Path::new(path), Bounds::default(), &|| !asked())?;
        let last = self.accounts_sessions(None).last(projects, path);
        let talked = last.map_or(0, |last| last.updated_ms);
        let told = self.used(path.to_owned(), &used, talked, hook::now_ms());
        asked().then_some(told)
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

    use hive_protocol::Frame;
    use serde_json::{Value, json};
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

        /// Writes the log of the session `id` in the worktree, which began with `content`.
        fn talked(&self, id: &str, content: Value) {
            let logs = self.dirs.0.path().join("claude-projects");
            let logs = logs.join(sessions::normalized(&self.path));
            std::fs::create_dir_all(&logs).unwrap();
            let line = json!({"type": "user", "cwd": self.path, "message": {"content": content}});
            std::fs::write(logs.join(format!("{id}.jsonl")), format!("{line}\n")).unwrap();
        }

        /// The next message queued for the app, at most 20 s from now.
        async fn next(&mut self) -> Control {
            let frame = tokio::time::timeout(Duration::from_secs(20), self.rx.recv()).await;
            frame.unwrap().unwrap().to_control().unwrap()
        }

        /// The next message as the app reads it, which is of `kind`.
        async fn answer(&mut self, kind: &str) -> Value {
            let message = serde_json::to_value(self.next().await).unwrap();
            assert_eq!(message["type"], kind, "{message}");
            message
        }

        async fn listed(&mut self) -> Value {
            let mut list = self.answer("archives").await;
            assert_eq!(list["error"], Value::Null);
            list["archives"].take()
        }

        /// The token, the session's title and the error of the worktree's plan.
        async fn plan(&mut self) -> (String, Value, Value) {
            self.state.plan_archive(&self.session, self.path.clone());
            let mut plan = self.answer("archive_plan").await;
            let token = plan["token"].as_str().unwrap().to_owned();
            (token, plan["session"].take(), plan["error"].take())
        }

        fn archive(&self, token: &str, accepted: &[ArchiveRisk]) {
            let path = self.path.clone();
            (self.state).archive_worktree(&self.session, path, token.into(), accepted.to_vec());
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_worktree_is_archived_listed_brought_back_and_its_archive_deleted() {
        let mut s = Setup::new();
        std::fs::write(Path::new(&s.path).join("new"), "n").unwrap();
        s.talked("s-1", json!("hi"));
        let (token, session, error) = s.plan().await;
        assert_eq!((&session, error), (&json!("hi"), Value::Null));
        s.archive(&token, &[]);
        let gone = s.answer("worktree_removed").await;
        assert_eq!(gone["path"], s.path);
        assert_eq!(gone["project"]["worktrees"].as_array().unwrap().len(), 1);
        assert!(!Path::new(&s.path).exists());
        let archives = s.listed().await;
        assert_eq!(archives.as_array().unwrap().len(), 1);
        let archive = &archives[0];
        assert_eq!(
            (&archive["name"], &archive["changed"]),
            (&json!("w"), &json!(1))
        );
        assert_eq!(archive["session"], session);
        let id = archive["id"].as_u64().unwrap();
        s.state.list_archives(&s.session);
        assert_eq!(s.listed().await, archives);
        s.state.plan_archive_restore(&s.session, id);
        let back = s.answer("archive_restore_plan").await;
        assert_eq!(back["resume"], "s-1");
        assert_eq!(
            (&back["path"], &back["branch"]),
            (&json!(s.path), &json!("w"))
        );
        // Not as it would come back: nothing is made.
        (s.state).restore_archive(&s.session, id, (s.path.clone(), None));
        assert_eq!(s.answer("archive_failed").await["id"], id);
        assert_eq!(s.listed().await, archives);
        assert!(!Path::new(&s.path).exists());
        (s.state).restore_archive(&s.session, id, (s.path.clone(), Some("w".into())));
        let made = s.answer("worktree_created").await;
        assert_eq!(made["path"], s.path);
        assert_eq!(made["project"]["worktrees"].as_array().unwrap().len(), 2);
        assert!(Path::new(&s.path).join("new").exists());
        assert!(s.listed().await[0]["restored_ms"].is_u64());
        s.state.delete_archive(&s.session, id);
        assert_eq!(s.listed().await, json!([]));
        // Already gone: as the user wants it.
        s.state.delete_archive(&s.session, id);
        assert_eq!(s.listed().await, json!([]));
        s.state.plan_archive_restore(&s.session, id);
        let gone = s.answer("archive_restore_plan").await;
        assert_eq!(gone["error"], "This archive is no longer there");
        // One whose project was moved goes too, and what stays there is said.
        let (token, ..) = s.plan().await;
        s.archive(&token, &[]);
        s.answer("worktree_removed").await;
        let id = s.listed().await[0]["id"].as_u64().unwrap();
        let moved = format!("{}-moved", s.root);
        std::fs::rename(&s.root, &moved).unwrap();
        s.state.delete_archive(&s.session, id);
        assert_eq!(s.listed().await, json!([]));
        let stays = s.answer("archive_failed").await["message"].take();
        let stays = stays.as_str().unwrap();
        assert!(stays.starts_with("The archive is deleted. "), "{stays}");
        assert!(stays.contains("Hive's refs under"), "{stays}");
        std::fs::rename(&moved, &s.root).unwrap();
        s.state.archives.leave();
        s.state.delete_archive(&s.session, id);
        let failed = s.answer("archive_failed").await;
        assert_eq!(failed["message"], "Hive is being uninstalled");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn what_may_not_be_archived_is_refused_with_why() {
        let mut s = Setup::new();
        let (token, session, _) = s.plan().await;
        // No session was ever there.
        assert_eq!(session, Value::Null);
        s.talked("s-1", json!([]));
        assert_eq!(s.plan().await.1, UNTITLED);
        // What is lost is not what the user saw.
        std::fs::write(Path::new(&s.path).join(".gitignore"), "new").unwrap();
        std::fs::write(Path::new(&s.path).join("new"), "n").unwrap();
        s.archive(&token, &[]);
        let failed = s.answer("archive_worktree_failed").await;
        assert_eq!(
            (&failed["path"], &failed["risk"]),
            (&json!(s.path), &Value::Null)
        );
        assert_eq!(s.listed().await, json!([]));
        assert!(Path::new(&s.path).join("new").exists());
        // A review, which is brought back or discarded.
        let reviews = s.state.projects.reviews();
        reviews.link(&s.root, &s.path, &s.root).unwrap();
        let (_, _, error) = s.plan().await;
        assert!(
            error.as_str().unwrap().starts_with("This is a review"),
            "{error}"
        );
        // The main worktree, of which nothing else is told.
        s.path = s.root.clone();
        let (token, session, error) = s.plan().await;
        assert_eq!((token.as_str(), session), ("", Value::Null));
        assert!(error.is_string());
        s.archive("", &[ArchiveRisk::Running, ArchiveRisk::Script]);
        s.answer("archive_worktree_failed").await;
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
        s.archive(&token, &[]);
        let failed = s.answer("archive_worktree_failed").await;
        assert!(
            failed["message"].as_str().unwrap().contains("refused"),
            "{failed}"
        );
        assert_eq!(failed["risk"], "script");
        assert!(Path::new(&s.path).exists());
        s.listed().await;
        // Agreeing to something else is no agreeing to that.
        s.archive(&token, &[ArchiveRisk::Running]);
        let failed = s.answer("archive_worktree_failed").await;
        assert_eq!(failed["risk"], "script");
        s.listed().await;
        s.archive(&token, &[ArchiveRisk::Script]);
        s.answer("worktree_removed").await;
        assert!(!Path::new(&s.path).exists());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_linked_worktrees_are_measured_until_nobody_asks() {
        let mut s = Setup::new();
        s.talked("s-1", json!("hi"));
        std::fs::write(Path::new(&s.path).join("big"), vec![1; 300_000]).unwrap();
        s.state
            .measure_worktrees(&s.session, "/not/followed".into());
        s.state.measure_worktrees(&s.session, s.root.clone());
        let used = s.answer("worktree_use").await;
        assert_eq!(
            (&used["path"], &used["partial"]),
            (&json!(s.path), &json!(false))
        );
        assert_eq!(used["idle"], false);
        assert!(used["bytes"].as_u64().unwrap() >= 300_000, "{used}");
        let last = used["last_use_ms"].as_u64().unwrap();
        assert!(hook::now_ms() - last < DAY, "{used}");
        // Asked and taken back while another is measured: nothing comes.
        let state = s.state.clone();
        let one = state.measuring.lock().await;
        s.state.measure_worktrees(&s.session, s.root.clone());
        s.session.measures.next();
        drop(one);
        s.state.list_archives(&s.session);
        assert_eq!(s.listed().await, json!([]));
        let _done = state.measuring.lock().await;
        assert!(s.rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_measure_nobody_asks_for_any_more_says_nothing() {
        let s = Setup::new();
        let projects = [s.state.projects.followed(&s.root).unwrap()];
        let measured = |asked: &dyn Fn() -> bool| s.state.measured(&projects, &s.path, asked);
        assert!(measured(&|| true).is_some());
        // From the start, then once all of it is read.
        assert!(measured(&|| false).is_none());
        let folders = std::cell::Cell::new(0);
        let whole = || folders.replace(folders.get() + 1) >= 0;
        assert!(measured(&whole).is_some());
        let (asks, asked) = (folders.get(), std::cell::Cell::new(1));
        assert!(measured(&|| asked.replace(asked.get() + 1) < asks).is_none());
        assert_eq!(asked.get(), asks + 1);
    }

    /// Whether the worktree is idle `days` after now, and when it was last used, counted from now.
    fn idle(s: &Setup, used: &Used, talked: u64, days: u64) -> (bool, u64) {
        let now = hook::now_ms() + days * DAY;
        let told = s.state.used(s.path.clone(), used, talked, now);
        let told = serde_json::to_value(told).unwrap();
        let last = told["last_use_ms"].as_u64().unwrap();
        (told["idle"].as_bool().unwrap(), (now - last) / DAY)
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

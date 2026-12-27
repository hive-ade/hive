//! `find_paths` (36.19): the files the line of a terminal under the mouse names
//! ([`terminal_paths`]), read from the folder its shell is in now.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use hive_protocol::multiplayer::SharedTerminal;
use hive_protocol::{Control, TerminalPath};

use super::State;
use super::session::Session;
use crate::{procs, projects, terminal_paths};

impl State {
    /// `find_paths` `query` on `session`'s terminal `channel` (its own, or one it watches), off
    /// the frame loop: answered with nothing for a terminal that is not open (a teammate's is
    /// not told: `terminal_paths` reaches them only of a worktree they were sent).
    pub(super) fn find_paths(
        self: &Arc<Self>,
        session: &Arc<Session>,
        channel: u32,
        query: u64,
        texts: Vec<String>,
    ) {
        let terminal = self.terminal_typed(session, channel);
        let (state, session, work) = (self.clone(), session.clone(), session.clone());
        work.spawn(async move {
            let (worktree, paths) = state.paths_of(&session, terminal, &texts).await;
            let found = Control::TerminalPaths {
                query,
                worktree,
                paths,
            };
            state.reply(&session, channel, &found);
        });
    }

    /// The worktree of `terminal` (the one it was opened in, still followed) and the file of it
    /// each of `texts` names; a teammate's `session` is told only of those it may open.
    async fn paths_of(
        &self,
        session: &Session,
        terminal: Option<u32>,
        texts: &[String],
    ) -> (Option<String>, Vec<Option<TerminalPath>>) {
        let listed = terminal.and_then(|id| self.listed().get(&id).cloned());
        let Some(SharedTerminal {
            id,
            cwd: opened,
            worktree: Some(worktree),
            ..
        }) = listed
        else {
            return (None, Vec::new());
        };
        let shell = (self.terminals.lock().await.get(&id)).map(|t| t.session);
        let paths = tokio::task::block_in_place(|| {
            let Ok(root) = self.projects.worktree(&worktree) else {
                return Vec::new();
            };
            let cwd = shell.and_then(|pid| procs::cwd(self.procs(), pid));
            let from = match cwd.filter(|cwd| cwd.is_dir()) {
                Some(cwd) if self.holds(&worktree, &cwd) => vec![cwd, root.clone()],
                // Elsewhere, another worktree inside this one included, a relative path is not
                // of this worktree: its file of the same name would be the wrong one.
                Some(_) => Vec::new(),
                None => vec![PathBuf::from(&opened), root.clone()],
            };
            // The owner may read any of it.
            let guest = (!session.owner()).then(|| self.readable(&worktree));
            let may = |path: &str| guest.as_ref().is_none_or(|readable| readable(path));
            terminal_paths::find(&root, &from, texts, &may)
        });
        (Some(worktree), paths)
    }

    /// Whether `worktree` is the followed worktree `folder` is in, the deepest one.
    fn holds(&self, worktree: &str, folder: &Path) -> bool {
        let projects = self.projects.list();
        projects::holder(&projects, folder).is_some_and(|(_, held)| held.path == worktree)
    }

    /// A service on Windows has no teammates (`share::State::readable` elsewhere).
    #[cfg(windows)]
    fn readable(&self, _worktree: &str) -> impl Fn(&str) -> bool {
        |_| false
    }
}

// Over a shared service: Unix only, as `share::testing` is.
#[cfg(unix)]
#[cfg(test)]
mod tests {
    use std::time::Duration;

    use hive_protocol::{Frame, ShareRole};
    use tokio::sync::mpsc::UnboundedReceiver;

    use super::super::share::testing::*;
    use super::super::{test_app, test_guest};
    use super::*;
    use crate::terminal::{LastOutput, Terminal};

    /// The next message on `rx`, with its channel.
    async fn next(rx: &mut UnboundedReceiver<Frame>) -> (u32, Control) {
        let frame = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await;
        let frame = frame.unwrap().unwrap();
        (frame.channel, frame.to_control().unwrap())
    }

    /// The service's terminal `id` runs a shell of pid `pid`, whose folder is `cwd`.
    async fn shell_in(state: &State, (id, pid): (u32, i32), cwd: &Path) {
        let procs::Source::Dir(procs) = state.procs() else {
            panic!("the real process table");
        };
        let of = procs.join(pid.to_string());
        std::fs::create_dir_all(&of).unwrap();
        let _ = std::fs::remove_file(of.join("cwd"));
        std::os::unix::fs::symlink(cwd, of.join("cwd")).unwrap();
        let terminal = Terminal {
            session: pid,
            watch: crate::watch::Watch::default(),
            last_output: LastOutput::new(),
            claude_dir: None,
        };
        state.terminals.lock().await.insert(id, terminal);
    }

    fn texts(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|t| (*t).to_owned()).collect()
    }

    fn answer(query: u64, worktree: Option<&str>, paths: &[Option<(&str, u32)>]) -> Control {
        let path = |(path, line): (&str, u32)| TerminalPath {
            path: path.into(),
            line: Some(line),
        };
        Control::TerminalPaths {
            query,
            worktree: worktree.map(str::to_owned),
            paths: paths.iter().map(|p| p.map(path)).collect(),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_line_s_paths_are_read_from_the_folder_its_shell_is_in() {
        let tmp = tempfile::tempdir().unwrap();
        let (state, shared, own) = two_spaces(tmp.path());
        let root = Path::new(&own);
        std::fs::create_dir(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.rs"), "a").unwrap();
        let (alice, mut rx, _) = test_app(&state, None);
        let _kept = fake_terminal(&state, &alice, (7, 1), &own);
        // Its shell unknown: the folder it was opened in.
        state.find_paths(&alice, 1, 1, texts(&["a.rs:3", "src/a.rs:4"]));
        let opened = answer(1, Some(&own), &[None, Some(("src/a.rs", 4))]);
        assert_eq!(next(&mut rx).await, (1, opened));
        shell_in(&state, (7, 41), &root.join("src")).await;
        state.find_paths(
            &alice,
            1,
            2,
            texts(&["a.rs:3", "../nope:1", "/etc/passwd:1"]),
        );
        let moved = answer(2, Some(&own), &[Some(("src/a.rs", 3)), None, None]);
        assert_eq!(next(&mut rx).await, (1, moved));
        // Moved out of the worktree, or into another one inside it: no relative path is this
        // worktree's, though it has a file of that name; an absolute one is.
        let inner = repo(root, "inner");
        std::fs::create_dir(Path::new(&inner).join("src")).unwrap();
        std::fs::write(Path::new(&inner).join("src/a.rs"), "a").unwrap();
        state.projects.add(&inner).unwrap();
        let whole = format!("{own}/src/a.rs:5");
        for elsewhere in [tmp.path(), Path::new(&inner), Path::new(&shared)] {
            shell_in(&state, (7, 41), elsewhere).await;
            state.find_paths(&alice, 1, 6, texts(&["src/a.rs:4", &whole]));
            let only = answer(6, Some(&own), &[None, Some(("src/a.rs", 5))]);
            assert_eq!(next(&mut rx).await, (1, only), "{elsewhere:?}");
        }
        // Its folder gone: as when it is unknown.
        shell_in(&state, (7, 41), &root.join("gone")).await;
        state.find_paths(&alice, 1, 7, texts(&["src/a.rs:4"]));
        let root_s = answer(7, Some(&own), &[Some(("src/a.rs", 4))]);
        assert_eq!(next(&mut rx).await, (1, root_s));
        // No terminal on that channel; one in no worktree; one no project has any more.
        state.find_paths(&alice, 9, 3, texts(&["src/a.rs:4"]));
        assert_eq!(next(&mut rx).await, (9, answer(3, None, &[])));
        let _bare = fake_terminal(&state, &alice, (8, 2), &own);
        state.listed().get_mut(&8).unwrap().worktree = None;
        state.find_paths(&alice, 2, 4, texts(&["src/a.rs:4"]));
        assert_eq!(next(&mut rx).await, (2, answer(4, None, &[])));
        state.listed().get_mut(&8).unwrap().worktree = Some("/gone".into());
        state.find_paths(&alice, 2, 5, texts(&["src/a.rs:4"]));
        assert_eq!(next(&mut rx).await, (2, answer(5, Some("/gone"), &[])));
        state.end_sharing();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_teammate_is_told_only_of_files_they_may_open() {
        let tmp = tempfile::tempdir().unwrap();
        let (state, shared, own) = two_spaces(tmp.path());
        std::fs::write(Path::new(&shared).join("a.rs"), "a").unwrap();
        std::fs::write(Path::new(&own).join("b.rs"), "b").unwrap();
        let (alice, _alice_rx, _) = test_app(&state, None);
        let _hers = fake_terminal(&state, &alice, (5, 1), &shared);
        let _private = fake_terminal(&state, &alice, (6, 2), &own);
        state.rescope(true);
        let (bob, mut rx, _out) = test_guest(&state, ShareRole::Viewer, None);
        bob.sent_worktree(&shared);
        state.watch_terminal(&bob, 3, (5, 0));
        while !matches!(next(&mut rx).await, (3, Control::Driving { .. })) {}
        let secret = format!("{own}/b.rs:1");
        let asked = ["a.rs:2", ".git/config:1", &secret, "../own/b.rs:1"];
        state.find_paths(&bob, 3, 1, texts(&asked));
        let told = answer(1, Some(&shared), &[Some(("a.rs", 2)), None, None, None]);
        assert_eq!(next(&mut rx).await, (3, told));
        // A terminal he does not watch, by the owner's channel or its id: nothing at all.
        for channel in [1, 2, 5, 6] {
            let terminal = state.terminal_typed(&bob, channel);
            let asked = texts(&["a.rs:2", "b.rs:1"]);
            let found = state.paths_of(&bob, terminal, &asked).await;
            assert_eq!(found, (None, vec![]), "{channel}");
        }
        // Another space's project inside the shared worktree: nothing of it shows through.
        let inner = repo(Path::new(&shared), "inner");
        std::fs::write(Path::new(&inner).join("c.rs"), "c").unwrap();
        state.projects.add(&inner).unwrap();
        state.find_paths(&bob, 3, 4, texts(&["inner/c.rs:1", "a.rs:2"]));
        let hidden = answer(4, Some(&shared), &[None, None]);
        assert_eq!(next(&mut rx).await, (3, hidden));
        // Nor a shared project's inside one that is not, asked of the latter.
        let nested = repo(Path::new(&own), "nested");
        std::fs::write(Path::new(&nested).join("d.rs"), "d").unwrap();
        let default = |s: &mut crate::spaces::Spaces| s.select(crate::spaces::DEFAULT_ID);
        state.projects.change_spaces(default).unwrap();
        state.projects.add(&nested).unwrap();
        assert!(state.readable(&nested)("d.rs"));
        assert!(!state.readable(&own)("nested/d.rs"));
        // The owner's app is told of both.
        let (again, mut hers, _) = test_app(&state, None);
        let _hers = fake_terminal(&state, &again, (5, 1), &shared);
        state.find_paths(&again, 1, 5, texts(&["inner/c.rs:1", "a.rs:2"]));
        let all = answer(
            5,
            Some(&shared),
            &[Some(("inner/c.rs", 1)), Some(("a.rs", 2))],
        );
        assert_eq!(next(&mut hers).await, (1, all));
        state.end_sharing();
    }
}

//! When the conflict radar runs, and what the apps are told of it (37.11, [`crate::conflicts`]).

use std::sync::Arc;
use std::time::{Duration, Instant};

use hive_protocol::Control;

use super::State;

/// Compares the current space's worktrees `settle` after something changed, then again as long as
/// a repository waits for its rest to end ([`crate::conflicts::Ran::next`]): one run at a time, of one
/// repository. None starts while the app window is hidden, as the health check (D18.11).
pub(super) async fn watch(state: Arc<State>, settle: Duration) {
    let mut visible = state.visible.subscribe();
    let mut next: Option<Instant> = None;
    loop {
        let settled = async {
            state.radar.woken().await;
            tokio::time::sleep(settle).await;
        };
        match next {
            Some(at) => tokio::select! {
                () = settled => {}
                () = tokio::time::sleep_until(at.into()) => {}
            },
            None => settled.await,
        }
        // Never an error: the sender lives in `state`.
        let _ = visible.wait_for(|visible| *visible).await;
        next = state.compare_worktrees().await;
    }
}

impl State {
    /// One run of the radar, and what changed told to the apps; when the next one is to be. Off
    /// the runtime's workers, so the service ends without waiting for it.
    pub(super) async fn compare_worktrees(self: &Arc<Self>) -> Option<Instant> {
        let state = self.clone();
        let run = move || state.radar.run(&state.projects.current(), Instant::now());
        let ran = tokio::task::spawn_blocking(run).await.unwrap_or_default();
        // Held while they are queued: a new app's list never passes a newer one.
        let mut told = self.conflicts.lock().await;
        for (project, worktrees) in ran.news {
            if worktrees.is_empty() {
                told.remove(&project);
            } else {
                told.insert(project.clone(), worktrees.clone());
            }
            self.to_app(0, &Control::Conflicts { project, worktrees })
                .await;
        }
        ran.next
    }

    /// Every project's conflicts, to a new app and to a reloaded UI.
    pub(super) async fn tell_conflicts(&self) {
        let told = self.conflicts.lock().await;
        for (project, worktrees) in told.iter() {
            let (project, worktrees) = (project.clone(), worktrees.clone());
            self.to_app(0, &Control::Conflicts { project, worktrees })
                .await;
        }
    }
}

// On Unix, as the radar's own over real repositories.
#[cfg(test)]
#[cfg(unix)]
mod tests;

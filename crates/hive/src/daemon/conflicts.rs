//! When the conflict radar runs, and what the apps are told of it (37.11, [`crate::conflicts`]).

use std::sync::Arc;
use std::time::{Duration, Instant};

use hive_protocol::Control;

use super::State;
use crate::conflicts;

/// Compares the current space's worktrees `settle` after something changed, then rests as long
/// as the run asks ([`conflicts::rest`]): one run at a time, and never more than a tenth of the
/// time. Paused while the app window is hidden, as the health check (D18.11).
pub(super) async fn watch(state: Arc<State>, settle: Duration) {
    let mut visible = state.visible.subscribe();
    loop {
        state.radar.woken().await;
        tokio::time::sleep(settle).await;
        // Never an error: the sender lives in `state`.
        let _ = visible.wait_for(|visible| *visible).await;
        let took = state.compare_worktrees().await;
        tokio::time::sleep(conflicts::rest(took)).await;
    }
}

impl State {
    /// One run of the radar, and what changed told to the apps; how long it took. Off the
    /// runtime's workers, so the service ends without waiting for it.
    pub(super) async fn compare_worktrees(self: &Arc<Self>) -> Duration {
        let (state, start) = (self.clone(), Instant::now());
        let run = move || state.radar.run(&state.projects.current(), start);
        let news = tokio::task::spawn_blocking(run).await.unwrap_or_default();
        // Held while they are queued: a new app's list never passes a newer one.
        let mut told = self.conflicts.lock().await;
        for (project, worktrees) in news {
            if worktrees.is_empty() {
                told.remove(&project);
            } else {
                told.insert(project.clone(), worktrees.clone());
            }
            self.to_app(0, &Control::Conflicts { project, worktrees })
                .await;
        }
        start.elapsed()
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

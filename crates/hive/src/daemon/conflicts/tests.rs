use std::path::Path;

use hive_protocol::Frame;
use tokio::sync::mpsc::UnboundedReceiver;

use super::super::{test_app, test_state};
use super::*;
use crate::health::tests::{commit, run};

/// A repository at `<top>/r`, followed by `state`, whose worktrees `one` and `two` both change
/// `a`; its id.
fn conflicting(top: &Path, state: &State) -> String {
    let root = crate::paths::canonical(top).unwrap().join("r");
    std::fs::create_dir(&root).unwrap();
    run(&root, &["init", "-q", "-b", "main"]);
    commit(&root, "a");
    for name in ["one", "two"] {
        let path = format!("../{name}");
        run(&root, &["worktree", "add", "-q", "-b", name, &path]);
        std::fs::write(root.join(path).join("a"), name).unwrap();
    }
    state.projects.add(&root.display().to_string()).unwrap();
    root.display().to_string()
}

/// The next `conflicts` sent, within `wait`: its project, and how many worktrees it names.
async fn next(sent: &mut UnboundedReceiver<Frame>, wait: Duration) -> Option<(String, usize)> {
    let frame = tokio::time::timeout(wait, sent.recv()).await.ok()??;
    match frame.to_control().unwrap() {
        Control::Conflicts { project, worktrees } => Some((project, worktrees.len())),
        other => panic!("{other:?}"),
    }
}

const SOON: Duration = Duration::from_secs(20);
const NEVER: Duration = Duration::from_millis(700);

#[tokio::test(flavor = "multi_thread")]
async fn the_apps_are_told_of_conflicts_once_the_health_check_saw_the_worktrees() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());
    let id = conflicting(dir.path(), &state);
    let (_app, mut sent, _) = test_app(&state, None);
    // None before anything is known.
    state.tell_conflicts().await;
    state.visible.send_replace(false);
    let watching = tokio::spawn(watch(state.clone(), Duration::ZERO));
    // The check notes every worktree, told or not.
    let noted = |state: &State| {
        let current = state.projects.current();
        tokio::task::block_in_place(|| state.health_changed(&current, None)).len()
    };
    assert_eq!(noted(&state), 3);
    // Not while the window is hidden.
    assert_eq!(next(&mut sent, NEVER).await, None);
    state.visible.send_replace(true);
    assert_eq!(next(&mut sent, SOON).await, Some((id.clone(), 2)));
    // A new app is told the same.
    state.tell_conflicts().await;
    assert_eq!(next(&mut sent, SOON).await, Some((id.clone(), 2)));
    // They no longer conflict: an old answer at once, the new one after a rest, then a new app is
    // told of nothing.
    run(&Path::new(&id).join("../one"), &["checkout", "-q", "a"]);
    noted(&state);
    assert_eq!(next(&mut sent, SOON).await, Some((id.clone(), 2)));
    assert_eq!(next(&mut sent, NEVER).await, None);
    assert_eq!(next(&mut sent, SOON).await, Some((id, 0)));
    state.tell_conflicts().await;
    assert_eq!(next(&mut sent, NEVER).await, None);
    watching.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_with_nothing_left_has_no_next_one_and_a_reloaded_ui_gets_the_conflicts() {
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(dir.path());
    let id = conflicting(dir.path(), &state);
    let (_app, mut sent, _) = test_app(&state, None);
    // Git ran many times.
    assert_eq!(state.compare_worktrees().await, None);
    assert_eq!(next(&mut sent, SOON).await, Some((id.clone(), 2)));
    state.snapshot().await;
    assert_eq!(next(&mut sent, SOON).await, Some((id, 2)));
}

use std::path::PathBuf;
use std::time::Duration;

use hive_protocol::ShareRole;
use tokio::io::DuplexStream;
use tokio::sync::mpsc::UnboundedReceiver;

use super::*;
use crate::daemon::{test_app, test_guest, test_state};

const NAME: &str = "claude-prompt-34209a7d-14a5-4fcc-b33e-11b012841fb5.md";
const WAIT: Duration = Duration::from_secs(5);

/// The next message queued for an app, and its channel.
async fn next(rx: &mut UnboundedReceiver<Frame>) -> (u32, Control) {
    let frame = tokio::time::timeout(WAIT, rx.recv()).await;
    let frame = frame.unwrap().unwrap();
    (frame.channel, frame.to_control().unwrap())
}

/// A prompt's file, by its folder's name, holding `text`.
fn written(dir: &tempfile::TempDir, folder: &str, text: &str) -> PathBuf {
    let path = dir.path().join(folder).join(NAME);
    std::fs::create_dir(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    path
}

fn read(path: &PathBuf) -> String {
    std::fs::read_to_string(path).unwrap()
}

/// A `hive edit`'s end of its connection.
struct Edit {
    reader: FramedRead<tokio::io::ReadHalf<DuplexStream>, FrameCodec>,
    _writer: tokio::io::WriteHalf<DuplexStream>,
    served: tokio::task::JoinHandle<()>,
}

/// Runs `hive edit <path>` in `terminal`, past its handshake.
fn edit(state: &Arc<State>, terminal: u32, path: &std::path::Path) -> Edit {
    let (client, server) = tokio::io::duplex(1 << 16);
    let (read, write) = tokio::io::split(server);
    let (state, path) = (state.clone(), path.to_str().unwrap().to_owned());
    let served = tokio::spawn(async move {
        let reader = FramedRead::new(read, FrameCodec);
        let writer = FramedWrite::new(write, FrameCodec);
        edit_prompt(&state, (terminal, &path), reader, writer).await;
    });
    let (read, writer) = tokio::io::split(client);
    Edit {
        reader: FramedRead::new(read, FrameCodec),
        _writer: writer,
        served,
    }
}

impl Edit {
    async fn told(&mut self) -> Control {
        let message = crate::query::next(&mut self.reader);
        tokio::time::timeout(WAIT, message).await.unwrap().unwrap()
    }

    async fn refused(mut self) {
        assert!(matches!(self.told().await, Control::Error { .. }));
        self.served.await.unwrap();
    }
}

/// The id of the prompt an app is shown on `channel`, holding `text`.
async fn shown(rx: &mut UnboundedReceiver<Frame>, channel: u32, text: &str) -> String {
    let (on, message) = next(rx).await;
    let Control::PromptOpened { prompt, content } = message else {
        panic!("{message:?}");
    };
    assert_eq!((on, content.as_str()), (channel, text));
    prompt
}

#[tokio::test(flavor = "multi_thread")]
async fn the_file_has_what_is_typed_and_claude_goes_on_once_the_tab_closes() {
    let tmp = tempfile::tempdir().unwrap();
    let state = test_state(tmp.path());
    let (app, mut rx, _out) = test_app(&state, None);
    // The app knows the terminal by a channel of its own.
    app.channels().map(3, 7);
    let path = written(&tmp, "a", "first");
    let mut waiting = edit(&state, 7, &path);
    let id = shown(&mut rx, 3, "first").await;
    assert_eq!(waiting.told().await, Control::PromptShown);
    state.set_prompt(&app, id.clone(), "typed".into());
    assert_eq!(read(&path), "typed");
    state.close_prompt(&app, id.clone(), Some("typed on".into()));
    assert_eq!(read(&path), "typed on");
    let closed = Control::PromptClosed { prompt: id.clone() };
    assert_eq!(waiting.told().await, closed);
    assert_eq!(next(&mut rx).await, (0, closed));
    waiting.served.await.unwrap();
    // Nothing is open any more: the next one says so.
    state.close_prompt(&app, id.clone(), None);
    let ended = Control::PromptEnded { prompt: id };
    assert_eq!(next(&mut rx).await, (0, ended));
    assert_eq!(read(&path), "typed on");
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_given_up_leave_the_text_it_came_with() {
    let tmp = tempfile::tempdir().unwrap();
    let state = test_state(tmp.path());
    let (app, mut rx, _out) = test_app(&state, None);
    app.channels().map(7, 7);
    let path = written(&tmp, "a", "first");
    let _waiting = edit(&state, 7, &path);
    let id = shown(&mut rx, 7, "first").await;
    state.set_prompt(&app, id.clone(), "typed".into());
    state.close_prompt(&app, id, None);
    assert_eq!(read(&path), "first");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_prompt_not_saved_stays_open_and_says_why() {
    let tmp = tempfile::tempdir().unwrap();
    let state = test_state(tmp.path());
    let (app, mut rx, _out) = test_app(&state, None);
    app.channels().map(7, 7);
    let path = written(&tmp, "a", "first");
    let mut waiting = edit(&state, 7, &path);
    let id = shown(&mut rx, 7, "first").await;
    let long = "x".repeat(hive_protocol::PROMPT_LIMIT + 1);
    let failed = Control::PromptFailed {
        prompt: id.clone(),
        message: "Cannot save the prompt: it is over 512 KiB; shorten it".into(),
    };
    state.set_prompt(&app, id.clone(), long.clone());
    assert_eq!(next(&mut rx).await, (0, failed.clone()));
    state.close_prompt(&app, id.clone(), Some(long));
    assert_eq!(next(&mut rx).await, (0, failed));
    state.close_prompt(&app, id.clone(), Some("short".into()));
    assert_eq!(waiting.told().await, Control::PromptShown);
    let closed = Control::PromptClosed { prompt: id };
    assert_eq!(waiting.told().await, closed);
    assert_eq!(read(&path), "short");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_app_is_told_once_nothing_waits_and_the_file_keeps_the_text() {
    let tmp = tempfile::tempdir().unwrap();
    let state = test_state(tmp.path());
    let (app, mut rx, _out) = test_app(&state, None);
    app.channels().map(7, 7);
    let path = written(&tmp, "a", "first");
    let waiting = edit(&state, 7, &path);
    let id = shown(&mut rx, 7, "first").await;
    state.set_prompt(&app, id.clone(), "typed".into());
    // Stopped with Ctrl+C, or killed with Claude or its terminal.
    let Edit {
        reader,
        _writer,
        served,
    } = waiting;
    drop((reader, _writer));
    served.await.unwrap();
    let ended = Control::PromptEnded { prompt: id.clone() };
    assert_eq!(next(&mut rx).await, (0, ended.clone()));
    state.set_prompt(&app, id, "too late".into());
    assert_eq!(next(&mut rx).await, (0, ended));
    assert_eq!(read(&path), "typed");
}

#[tokio::test(flavor = "multi_thread")]
async fn two_prompts_at_once_are_apart_and_each_app_has_its_own_terminals() {
    let tmp = tempfile::tempdir().unwrap();
    let state = test_state(tmp.path());
    let (one, mut one_rx, _one) = test_app(&state, None);
    let (two, mut two_rx, _two) = test_app(&state, None);
    one.channels().map(7, 7);
    two.channels().map(7, 8);
    let (a, b) = (written(&tmp, "a", "a"), written(&tmp, "b", "b"));
    let _first = edit(&state, 7, &a);
    let first = shown(&mut one_rx, 7, "a").await;
    let _second = edit(&state, 8, &b);
    let second = shown(&mut two_rx, 7, "b").await;
    assert_ne!(first, second);
    state.set_prompt(&one, first.clone(), "aa".into());
    state.set_prompt(&two, second, "bb".into());
    assert_eq!((read(&a), read(&b)), ("aa".into(), "bb".into()));
    // The same prompt is shown once.
    edit(&state, 7, &a).refused().await;
    // A page reloaded, or a link that came back, is shown its own again, as typed so far.
    state.prompts_to(&one);
    assert_eq!(shown(&mut one_rx, 7, "aa").await, first);
    assert!(one_rx.try_recv().is_err());
    assert!(two_rx.try_recv().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn what_hive_is_not_to_show_is_refused_at_once() {
    let tmp = tempfile::tempdir().unwrap();
    let state = test_state(tmp.path());
    let path = written(&tmp, "a", "a");
    // No app at all, then one that does not have the terminal.
    edit(&state, 7, &path).refused().await;
    let (app, mut rx, _out) = test_app(&state, None);
    edit(&state, 7, &path).refused().await;
    app.channels().map(7, 7);
    // Not a prompt.
    let other = tmp.path().join("COMMIT_EDITMSG");
    std::fs::write(&other, "x").unwrap();
    edit(&state, 7, &other).refused().await;
    // Closed, held for its Undo.
    state.holds.keep(7);
    edit(&state, 7, &path).refused().await;
    state.holds.give(7);
    // The user keeps their own editor.
    let mut settings = state.settings.get().0;
    settings.agents.prompt_in_hive = false;
    state.settings.set(settings.clone()).unwrap();
    edit(&state, 7, &path).refused().await;
    settings.agents.prompt_in_hive = true;
    state.settings.set(settings).unwrap();
    assert!(rx.try_recv().is_err());
    // As many as may be open, and one more.
    let mut open = Vec::new();
    for i in 0..MOST {
        open.push(edit(&state, 7, &written(&tmp, &format!("m{i}"), "m")));
        shown(&mut rx, 7, "m").await;
    }
    edit(&state, 7, &path).refused().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammate_is_never_shown_a_prompt() {
    let tmp = tempfile::tempdir().unwrap();
    let state = test_state(tmp.path());
    let space = Some(crate::spaces::DEFAULT_ID);
    let (bob, mut bob_rx, _bob) = test_guest(&state, ShareRole::Collaborator, space);
    let (_app, mut rx, _out) = test_app(&state, None);
    // Bob's own terminal: his keys, the owner's files.
    bob.channels().map(7, 7);
    let path = written(&tmp, "a", "SECRET-MARK");
    edit(&state, 7, &path).refused().await;
    // One sent him by mistake is not delivered.
    let message = Control::PromptOpened {
        prompt: "1".into(),
        content: "SECRET-MARK".into(),
    };
    state.reply(&bob, 7, &message);
    state.prompts_to(&bob);
    assert!(bob_rx.try_recv().is_err());
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn a_mark_that_cannot_be_removed_is_only_a_warning() {
    let tmp = tempfile::tempdir().unwrap();
    let state = test_state(tmp.path());
    // A folder where the wrapper's mark goes.
    let mark = tmp.path().join("own-editor");
    std::fs::create_dir(&mark).unwrap();
    crate::daemon::own_editor(tmp.path(), &state.settings);
    assert!(mark.is_dir());
    // Hive's editor is still what the settings say.
    assert!(state.settings.prompt_in_hive());
}

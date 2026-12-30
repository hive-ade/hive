use std::path::PathBuf;
use std::time::Duration;

use hive_protocol::ShareRole;
use tokio::io::DuplexStream;
use tokio::sync::mpsc::UnboundedReceiver;

use super::*;
use crate::daemon::drive::Drive;
use crate::daemon::{resources, test_app, test_guest};
use crate::{terminal, watch};

const NAME: &str = "claude-prompt-34209a7d-14a5-4fcc-b33e-11b012841fb5.md";
const WAIT: Duration = Duration::from_secs(5);

/// A test service whose terminals `ids` each run a shell, and Claude in it, which runs
/// `hive edit` ([`editor`]).
async fn service(dir: &std::path::Path, ids: impl IntoIterator<Item = u32>) -> Arc<State> {
    let (state, processes) = resources::tests::service(dir);
    for id in ids {
        let shell = editor(id) - 2;
        processes.run(shell, 1);
        processes.run(shell + 1, shell);
        processes.run(shell + 2, shell + 1);
        let terminal = terminal::Terminal {
            session: shell,
            watch: watch::Watch::default(),
            last_output: terminal::LastOutput::new(),
            claude_dir: None,
        };
        state.terminals.lock().await.insert(id, terminal);
    }
    state
}

/// The pid of `terminal`'s `hive edit`.
fn editor(terminal: u32) -> i32 {
    1000 + 10 * terminal.cast_signed()
}

/// `terminal`'s `hive edit`, as its connection says.
fn by(terminal: u32) -> Option<Id> {
    Some((editor(terminal), 7))
}

/// Long enough after a prompt for the next one of its terminal.
async fn apart() {
    tokio::time::sleep(APART).await;
}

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
    edit_by(state, by(terminal), terminal, path)
}

/// [`edit`], by the process `peer`.
fn edit_by(state: &Arc<State>, peer: Option<Id>, terminal: u32, path: &std::path::Path) -> Edit {
    let (client, server) = tokio::io::duplex(1 << 16);
    let (read, write) = tokio::io::split(server);
    let (state, path) = (state.clone(), path.to_str().unwrap().to_owned());
    let served = tokio::spawn(async move {
        let reader = FramedRead::new(read, FrameCodec);
        let writer = FramedWrite::new(write, FrameCodec);
        let asked = Asked {
            terminal,
            path: &path,
            peer,
        };
        edit_prompt(&state, asked, reader, writer).await;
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
    let state = service(tmp.path(), [7]).await;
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
    let state = service(tmp.path(), [7]).await;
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
    let state = service(tmp.path(), [7]).await;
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
    let state = service(tmp.path(), [7]).await;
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
    let state = service(tmp.path(), [7, 8]).await;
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
    // A page reloaded, or a link that came back, is shown its own again, as typed so far.
    state.prompts_to(&one);
    assert_eq!(shown(&mut one_rx, 7, "aa").await, first);
    assert!(one_rx.try_recv().is_err());
    assert!(two_rx.try_recv().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn what_hive_is_not_to_show_is_refused_at_once() {
    let tmp = tempfile::tempdir().unwrap();
    let state = service(tmp.path(), 7..100).await;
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
    for id in (7..).take(MOST) {
        app.channels().map(id, id);
        open.push(edit(&state, id, &written(&tmp, &format!("m{id}"), "m")));
        shown(&mut rx, id, "m").await;
    }
    app.channels().map(99, 99);
    edit(&state, 99, &path).refused().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_what_runs_in_a_terminal_gets_its_tab() {
    let tmp = tempfile::tempdir().unwrap();
    let state = service(tmp.path(), [7, 8]).await;
    let (app, mut rx, _out) = test_app(&state, None);
    app.channels().map(7, 7);
    app.channels().map(9, 9);
    let path = written(&tmp, "a", "a");
    // Another terminal's program, one of none of them, and one the system does not name.
    // Nor one that ended, its pid another's by now.
    let reused = Some((editor(7), 6));
    for peer in [by(8), Some((4000, 7)), Some((0, 7)), reused, None] {
        edit_by(&state, peer, 7, &path).refused().await;
    }
    // A terminal that is not there any more.
    edit_by(&state, by(7), 9, &path).refused().await;
    assert!(rx.try_recv().is_err());
    // The terminal's own shell, replaced by `hive edit`.
    let _waiting = edit_by(&state, Some((editor(7) - 2, 7)), 7, &path);
    shown(&mut rx, 7, "a").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_that_gave_up_waiting_gets_no_tab() {
    let tmp = tempfile::tempdir().unwrap();
    let state = service(tmp.path(), [7]).await;
    let (app, mut rx, _out) = test_app(&state, None);
    app.channels().map(7, 7);
    let path = written(&tmp, "a", "a");
    // The check of who asks is held up, as on a busy machine.
    let busy = state.terminals.lock().await;
    let Edit {
        reader,
        _writer,
        served,
    } = edit(&state, 7, &path);
    tokio::task::yield_now().await;
    drop((reader, _writer));
    drop(busy);
    served.await.unwrap();
    assert!(rx.try_recv().is_err());
    assert!(state.prompts.open().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn one_that_goes_as_its_tab_closes_is_not_said_to_have_ended() {
    let tmp = tempfile::tempdir().unwrap();
    let state = service(tmp.path(), [7]).await;
    let (app, mut rx, _out) = test_app(&state, None);
    app.channels().map(7, 7);
    let path = written(&tmp, "a", "a");
    let waiting = edit(&state, 7, &path);
    let id = shown(&mut rx, 7, "a").await;
    // The close has it, and has not told `hive edit` yet.
    let closing = state.prompts.take(&id).unwrap();
    let Edit {
        reader,
        _writer,
        served,
    } = waiting;
    drop((reader, _writer));
    served.await.unwrap();
    drop(closing);
    // The app hears of the close alone.
    assert!(rx.try_recv().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_app_that_drives_the_terminal_saves_its_prompt() {
    let tmp = tempfile::tempdir().unwrap();
    let state = service(tmp.path(), [7]).await;
    let (old, mut old_rx, _old) = test_app(&state, None);
    old.channels().map(7, 7);
    let path = written(&tmp, "a", "first");
    let _waiting = edit(&state, 7, &path);
    let id = shown(&mut old_rx, 7, "first").await;
    // Another app of the owner's has the terminal now, and typed.
    let (new, _new_rx, _new) = test_app(&state, None);
    let drive = Drive {
        session: Some(new.id),
        login: String::new(),
        name: String::new(),
        app_id: None,
        guest: false,
    };
    state.drives.set(7, drive);
    state.set_prompt(&new, id.clone(), "newer".into());
    let failed = Control::PromptFailed {
        prompt: id.clone(),
        message: "Cannot save the prompt: another app has its terminal now".into(),
    };
    state.set_prompt(&old, id.clone(), "older".into());
    assert_eq!(next(&mut old_rx).await, (0, failed.clone()));
    state.close_prompt(&old, id, Some("older".into()));
    assert_eq!(next(&mut old_rx).await, (0, failed));
    assert_eq!(read(&path), "newer");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_has_one_prompt_open_and_not_one_right_after_another() {
    let tmp = tempfile::tempdir().unwrap();
    let state = service(tmp.path(), [7, 8]).await;
    let (app, mut rx, _out) = test_app(&state, None);
    app.channels().map(7, 7);
    app.channels().map(8, 8);
    let (a, b) = (written(&tmp, "a", "a"), written(&tmp, "b", "b"));
    let _waiting = edit(&state, 7, &a);
    let first = shown(&mut rx, 7, "a").await;
    apart().await;
    edit(&state, 7, &b).refused().await;
    // Another terminal is not held up, but the same prompt is shown once.
    edit(&state, 8, &a).refused().await;
    let _second = edit(&state, 8, &b);
    shown(&mut rx, 8, "b").await;
    // Closed: the next opens.
    state.close_prompt(&app, first, None);
    let (_, closed) = next(&mut rx).await;
    assert!(matches!(closed, Control::PromptClosed { .. }), "{closed:?}");
    let _again = edit(&state, 7, &a);
    let again = shown(&mut rx, 7, "a").await;
    // Not at once, whatever closed it.
    state.close_prompt(&app, again, None);
    let prompts = &state.prompts;
    let last = prompts.last.lock().unwrap().clone();
    let (_, now) = last.into_iter().find(|(of, _)| *of == 7).unwrap();
    assert!(!prompts.due(7, now));
    assert!(!prompts.due(7, now + APART / 2));
    assert!(prompts.due(7, now + APART));
    assert_eq!(prompts.last.lock().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teammate_is_never_shown_a_prompt() {
    let tmp = tempfile::tempdir().unwrap();
    let state = service(tmp.path(), [7]).await;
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

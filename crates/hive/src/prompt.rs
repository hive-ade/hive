//! Claude's prompt in Hive (38.11): `hive edit`, the program Claude Code's Ctrl+G runs in Hive's
//! terminals. The `claude` wrapper sets `VISUAL` to [`SCRIPT`], which runs it; everything Claude
//! runs inherits that `VISUAL` (`git commit`, `crontab -e`), so only a file that is Claude's prompt
//! ([`PromptFile::open`]) is shown in Hive, and anything else replaces `hive edit` by the user's
//! own editor ([`own`]), as does a prompt no app can show.
//!
//! The prompt's text is private: it is never logged, and kept nowhere but in Claude's own file.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::pin::pin;
use std::process::Command;
use std::time::Duration;

use futures_util::SinkExt;
use hive_protocol::{Control, Frame, FrameCodec, PROMPT_LIMIT, Role};
use nix::libc::{O_NOFOLLOW, O_NONBLOCK};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_util::codec::{FramedRead, FramedWrite};

use crate::VERSION;
use crate::paths::Paths;

mod terminal;

/// The editor the wrapper gives Claude, in Hive's bin folder: `hive edit` with no argument of its
/// own, so it works whether or not `VISUAL` is split on spaces.
pub const SCRIPT: &str = "hive-edit";

/// The user's own `VISUAL`, handed on by the wrapper; unset when they had none.
pub const USER_VISUAL: &str = "HIVE_USER_VISUAL";

/// How long the service has to say that an app shows the prompt; past it, the user's own editor.
const ASK_TIME: Duration = Duration::from_secs(3);

/// How often `hive edit` looks whether what started it is still there.
const PARENT_CHECK: Duration = Duration::from_secs(1);

/// What the terminal shows meanwhile.
const WAITING: &str = "Editing this prompt in Hive. Close its tab to go on here (Ctrl+C stops \
                       waiting; what you typed is kept).";

/// Whether `name` is one Claude Code gives a prompt's file: `claude-prompt-<uuid>.md`.
fn is_prompt_name(name: &OsStr) -> bool {
    let id = (name.to_str())
        .and_then(|name| name.strip_prefix("claude-prompt-"))
        .and_then(|name| name.strip_suffix(".md"));
    id.is_some_and(|id| {
        id.len() == 36
            && id.bytes().enumerate().all(|(i, byte)| match i {
                8 | 13 | 18 | 23 => byte == b'-',
                _ => byte.is_ascii_hexdigit(),
            })
    })
}

/// Claude's file of a prompt, held open: every save goes to the very file that was checked,
/// whatever its path names by then, and keeps its mode.
pub struct PromptFile {
    file: File,
    /// The text it came with.
    original: String,
    /// The text last saved.
    text: String,
    /// Whether the file holds `text`: not once a save failed, maybe halfway.
    saved: bool,
}

/// Without its text, which is private.
impl fmt::Debug for PromptFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        (f.debug_struct("PromptFile").field("file", &self.file)).finish_non_exhaustive()
    }
}

impl PromptFile {
    /// Opens the prompt at `path`, absolute: named as one, a regular file of the user's own with
    /// no other name, itself no link, at most [`PROMPT_LIMIT`] bytes of UTF-8. Refused otherwise.
    pub fn open(path: &Path) -> io::Result<Self> {
        Self::open_as(path, nix::unistd::getuid().as_raw())
    }

    fn open_as(path: &Path, uid: u32) -> io::Result<Self> {
        let refused = || io::Error::other("not a prompt of Claude's");
        if !path.is_absolute() || !path.file_name().is_some_and(is_prompt_name) {
            return Err(refused());
        }
        // Never waits for a FIFO's other end.
        let file = (File::options().read(true).write(true))
            .custom_flags(O_NOFOLLOW | O_NONBLOCK)
            .open(path)?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.uid() != uid || meta.nlink() != 1 {
            return Err(refused());
        }
        // One byte more than it may hold, so one that grew meanwhile is refused too.
        let mut bytes = Vec::new();
        (&file)
            .take(PROMPT_LIMIT as u64 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > PROMPT_LIMIT {
            return Err(refused());
        }
        let text = String::from_utf8(bytes).map_err(|_| refused())?;
        Ok(Self {
            file,
            original: text.clone(),
            text,
            saved: true,
        })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether `other` is the same file.
    pub fn is(&self, other: &Self) -> bool {
        let id = |file: &File| file.metadata().map(|m| (m.dev(), m.ino())).ok();
        id(&self.file) == id(&other.file)
    }

    /// Saves `text` (`None`: the text it came with); nothing is written when it is there already.
    pub fn save(&mut self, text: Option<String>) -> io::Result<()> {
        self.save_with(text, |file, bytes| file.write_all_at(bytes, 0))
    }

    /// [`Self::save`], `write` putting the bytes at the start of the file.
    fn save_with(
        &mut self,
        text: Option<String>,
        write: impl FnOnce(&File, &[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        let text = text.unwrap_or_else(|| self.original.clone());
        if text.len() > PROMPT_LIMIT {
            let most = PROMPT_LIMIT / 1024;
            return Err(io::Error::other(format!(
                "it is over {most} KiB; shorten it"
            )));
        }
        if !self.saved || text != self.text {
            self.saved = false;
            write(&self.file, text.as_bytes())?;
            self.file.set_len(text.len() as u64)?;
            self.text = text;
            self.saved = true;
        }
        Ok(())
    }
}

/// The prompt `hive edit` was run for, when `args` are one and nothing else. Its path is sent as
/// text: one that is not UTF-8 is not one Claude makes.
pub fn prompt(args: &[OsString]) -> Option<String> {
    let [path] = args else {
        return None;
    };
    let path = std::path::absolute(path).ok()?;
    PromptFile::open(&path).ok()?;
    path.into_os_string().into_string().ok()
}

/// Has the app show the prompt `path` of `terminal`, and waits until the user is done with it.
/// `false`: nothing shows it. Once shown it is `true` whatever ends the wait: the file has the
/// text as last typed. Asked to end meanwhile, it is `true` too: no other editor starts then.
pub async fn edit(paths: &Paths, terminal: u32, path: String) -> bool {
    waited(paths, terminal, path).await.is_some()
}

async fn waited(paths: &Paths, terminal: u32, path: String) -> Option<()> {
    // Looked at first: Claude may end before the prompt shows.
    let parent = nix::unistd::getppid;
    let started = parent();
    let mut ending = pin!(terminal::ending().ok()?);
    let mut held = terminal::Held::take();
    let shown = tokio::time::timeout(ASK_TIME, async {
        ask(paths.connect().await.ok()?, terminal, path).await
    });
    let mut reader = tokio::select! {
        shown = shown => shown.ok().flatten()?,
        () = &mut ending => return Some(()),
    };
    // Never `eprintln!`: a panic, on a terminal that is gone, would leave its keys taken.
    let _ = writeln!(io::stderr(), "{WAITING}");
    let ctrl_c = async {
        match &mut held {
            Some(held) => held.ctrl_c().await,
            None => std::future::pending().await,
        }
    };
    tokio::select! {
        () = closed(&mut reader) => {}
        () = gone(|| parent() == started, PARENT_CHECK) => {}
        () = ending => {}
        () = ctrl_c => {}
    }
    Some(())
}

/// Asks the service on `stream` to show the prompt; where its end is told, once an app does.
async fn ask<S: AsyncRead + AsyncWrite>(
    stream: S,
    terminal: u32,
    path: String,
) -> Option<FramedRead<Link<S>, FrameCodec>> {
    let (read, write) = tokio::io::split(stream);
    let mut reader = FramedRead::new(read, FrameCodec);
    let mut writer = FramedWrite::new(write, FrameCodec);
    let hello = Control::hello(Role::Hook, VERSION);
    for message in [hello, Control::EditPrompt { path }] {
        let frame = Frame::control(terminal, &message);
        writer.send(frame).await.ok()?;
    }
    let welcome = crate::query::next(&mut reader).await.ok()?;
    let answer = crate::query::next(&mut reader).await.ok()?;
    let shown = matches!(
        (welcome, answer),
        (Control::Welcome { .. }, Control::PromptShown)
    );
    shown.then_some(reader)
}

type Link<S> = tokio::io::ReadHalf<S>;

/// Returns once the user is done with the prompt, or the service is gone.
async fn closed<R: AsyncRead + Unpin>(reader: &mut FramedRead<R, FrameCodec>) {
    while let Ok(message) = crate::query::next(reader).await {
        if matches!(message, Control::PromptClosed { .. }) {
            break;
        }
    }
}

/// Returns once `there` is false: Claude was killed, so nobody reads the prompt any more.
async fn gone(there: impl Fn() -> bool, every: Duration) {
    while there() {
        tokio::time::sleep(every).await;
    }
}

/// Replaces this process by the user's own editor with `args`; returns only why it could not.
pub fn own(args: &[OsString]) -> io::Error {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let found = |name: &str| std::env::split_paths(&path).any(|dir| dir.join(name).is_file());
    let mut editor = own_command(&|name| std::env::var_os(name), &found, args);
    let err = editor.exec();
    let name = editor.get_program().display();
    io::Error::new(err.kind(), format!("cannot run your editor {name}: {err}"))
}

/// The user's own editor with `args`, in the environment the wrapper found.
fn own_command(
    var: &dyn Fn(&str) -> Option<OsString>,
    found: &dyn Fn(&str) -> bool,
    args: &[OsString],
) -> Command {
    let words = own_editor(var, found);
    let mut editor = Command::new(&words[0]);
    editor.args(&words[1..]).args(args);
    if let Some(visual) = user_visual(var) {
        restore(visual, |name, value| {
            match value {
                Some(value) => editor.env(name, value),
                None => editor.env_remove(name),
            };
        });
    }
    editor
}

/// When `VISUAL` is Hive's: the user's own to put back, `None` when they had none.
pub fn user_visual(var: &dyn Fn(&str) -> Option<OsString>) -> Option<Option<OsString>> {
    let hives = is_hives(&words(&var("VISUAL")?));
    hives.then(|| var(USER_VISUAL).filter(|visual| !visual.is_empty()))
}

/// Sets the environment, through `set`, as the wrapper found it.
pub fn restore(visual: Option<OsString>, mut set: impl FnMut(&str, Option<OsString>)) {
    set("VISUAL", visual);
    set(USER_VISUAL, None);
}

/// The user's own editor, as words: their `VISUAL`, else their `EDITOR`, else what the programs
/// that ask for one use without either: `editor` where the system has it (Debian's choice of
/// one), or `vi`. Never Hive's own, which would run itself for ever.
fn own_editor(
    var: &dyn Fn(&str) -> Option<OsString>,
    found: &dyn Fn(&str) -> bool,
) -> Vec<OsString> {
    let named = ["VISUAL", USER_VISUAL, "EDITOR"].into_iter();
    let theirs = named
        .filter_map(var)
        .map(|value| words(&value))
        .find(|words| !words.is_empty() && !is_hives(words));
    theirs.unwrap_or_else(|| {
        let editor = found("editor") && cfg!(target_os = "linux");
        vec![if editor { "editor" } else { "vi" }.into()]
    })
}

/// Whether the editor `words` is `hive edit`.
fn is_hives(words: &[OsString]) -> bool {
    let name = words
        .first()
        .and_then(|program| Path::new(program).file_name());
    name == Some(OsStr::new(SCRIPT))
        || (name == Some(OsStr::new("hive")) && words.get(1).is_some_and(|arg| arg == "edit"))
}

/// An editor's value as its program and arguments, as a shell reads it but with nothing expanded
/// or run: split at blanks, but for what quotes or a backslash keep. The path of a program that
/// is there, blanks and all, is one word.
fn words(value: &OsStr) -> Vec<OsString> {
    if Path::new(value).is_absolute() && Path::new(value).is_file() {
        return vec![value.to_owned()];
    }
    let mut words = Vec::new();
    let mut word: Option<Vec<u8>> = None;
    let mut quote = None;
    let mut bytes = value.as_bytes().iter().copied();
    while let Some(byte) = bytes.next() {
        match (quote, byte) {
            (Some(open), _) if byte == open => quote = None,
            (None, b'\'' | b'"') => {
                quote = Some(byte);
                word.get_or_insert_default();
            }
            (None | Some(b'"'), b'\\') => word.get_or_insert_default().extend(bytes.next()),
            (None, _) if byte.is_ascii_whitespace() => words.extend(word.take()),
            _ => word.get_or_insert_default().push(byte),
        }
    }
    words.extend(word);
    words.into_iter().map(OsString::from_vec).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::PathBuf;

    use futures_util::StreamExt;

    use super::*;

    const NAME: &str = "claude-prompt-34209a7d-14a5-4fcc-b33e-11b012841fb5.md";

    /// A prompt holding `text` in a folder of its own.
    fn written(text: impl AsRef<[u8]>) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(NAME);
        std::fs::write(&path, text).unwrap();
        (dir, path)
    }

    #[test]
    fn only_claudes_name_for_a_prompt_is_one() {
        assert!(is_prompt_name(OsStr::new(NAME)));
        for other in [
            "COMMIT_EDITMSG",
            "claude-prompt-.md",
            "claude-prompt-34209a7d-14a5-4fcc-b33e-11b012841fb5",
            "34209a7d-14a5-4fcc-b33e-11b012841fb5.md",
            "claude-prompt-34209a7d-14a5-4fcc-b33e-11b012841fb.md",
            "claude-prompt-34209a7d-14a5-4fcc-b33e-11b012841fb55.md",
            "claude-prompt-34209a7d014a5-4fcc-b33e-11b012841fb5.md",
            "claude-prompt-34209a7d-14a5-4fcc-b33e-11b012841fbg.md",
        ] {
            assert!(!is_prompt_name(OsStr::new(other)), "{other}");
        }
        assert!(!is_prompt_name(OsStr::from_bytes(b"claude-prompt-\xff.md")));
    }

    #[test]
    fn a_prompt_is_read_and_saved_in_place_with_its_mode() {
        let (_dir, path) = written("a long first text\r\n");
        std::fs::set_permissions(&path, PermissionsExt::from_mode(0o600)).unwrap();
        let before = std::fs::metadata(&path).unwrap();
        let mut prompt = PromptFile::open(&path).unwrap();
        assert_eq!(prompt.text(), "a long first text\r\n");
        prompt.save(Some("short é".into())).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "short é");
        assert_eq!(prompt.text(), "short é");
        let after = std::fs::metadata(&path).unwrap();
        assert_eq!((after.ino(), after.mode()), (before.ino(), before.mode()));
        // Given up: the text it came with.
        prompt.save(None).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "a long first text\r\n"
        );
    }

    #[test]
    fn a_save_reaches_only_the_file_that_was_opened() {
        let (dir, path) = written("mine");
        let mut prompt = PromptFile::open(&path).unwrap();
        let secret = dir.path().join("secret");
        std::fs::write(&secret, "secret").unwrap();
        std::fs::remove_file(&path).unwrap();
        symlink(&secret, &path).unwrap();
        prompt.save(Some("typed".into())).unwrap();
        assert_eq!(std::fs::read_to_string(&secret).unwrap(), "secret");
    }

    #[test]
    fn anything_but_a_file_of_the_users_own_is_refused() {
        let (dir, path) = written("x");
        assert!(PromptFile::open(&path).is_ok());
        assert!(PromptFile::open_as(&path, nix::unistd::getuid().as_raw() + 1).is_err());
        assert!(PromptFile::open(Path::new(NAME)).is_err());
        // Another name for the same file.
        let other = dir.path().join("other");
        std::fs::hard_link(&path, &other).unwrap();
        assert!(PromptFile::open(&path).is_err());
        assert!(PromptFile::open(&other).is_err());
        std::fs::remove_file(&path).unwrap();
        // A link to it, a folder and a FIFO, which nothing writes to.
        symlink(&other, &path).unwrap();
        assert!(PromptFile::open(&path).is_err());
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(PromptFile::open(&path).is_err());
        std::fs::remove_dir(&path).unwrap();
        nix::unistd::mkfifo(&path, nix::sys::stat::Mode::S_IRWXU).unwrap();
        assert!(PromptFile::open(&path).is_err());
        // Not text.
        let (_dir, path) = written(b"\xff");
        assert!(PromptFile::open(&path).is_err());
    }

    #[test]
    fn a_prompt_has_a_limit_both_ways() {
        let (_dir, path) = written("x".repeat(PROMPT_LIMIT));
        let mut prompt = PromptFile::open(&path).unwrap();
        prompt.save(Some("y".repeat(PROMPT_LIMIT))).unwrap();
        let err = prompt.save(Some("z".repeat(PROMPT_LIMIT + 1))).unwrap_err();
        assert_eq!(err.to_string(), "it is over 512 KiB; shorten it");
        assert!(prompt.text().starts_with('y'));
        let (_dir, path) = written("x".repeat(PROMPT_LIMIT + 1));
        assert!(PromptFile::open(&path).is_err());
    }

    #[test]
    fn a_save_cut_halfway_is_made_good_by_the_next() {
        let (_dir, path) = written("first text");
        let mut prompt = PromptFile::open(&path).unwrap();
        // The disk is full after the first half.
        let cut = |file: &File, bytes: &[u8]| {
            file.write_all_at(&bytes[..bytes.len() / 2], 0)?;
            Err(io::ErrorKind::StorageFull.into())
        };
        let read = || std::fs::read_to_string(&path).unwrap();
        assert!(prompt.save_with(Some("TYPED ON IT".into()), cut).is_err());
        assert_eq!(read(), "TYPED text");
        assert_eq!(prompt.text(), "first text");
        // Given up: the text it came with, written though it was the last one saved.
        prompt.save(None).unwrap();
        assert_eq!(read(), "first text");
        // There already: nothing is written.
        prompt.save_with(None, cut).unwrap();
        assert!(prompt.save_with(Some("again".into()), cut).is_err());
        prompt.save(Some("again".into())).unwrap();
        assert_eq!(read(), "again");
    }

    #[test]
    fn a_prompts_text_is_not_in_its_debug_output() {
        let (_dir, path) = written("SECRET-MARK");
        let shown = format!("{:?}", PromptFile::open(&path).unwrap());
        assert!(shown.starts_with("PromptFile"), "{shown}");
        assert!(!shown.contains("SECRET-MARK"), "{shown}");
    }

    #[test]
    fn two_prompts_are_the_same_only_when_their_file_is() {
        let (_a, one) = written("x");
        let (_b, two) = written("x");
        let open = |path: &Path| PromptFile::open(path).unwrap();
        assert!(open(&one).is(&open(&one)));
        assert!(!open(&one).is(&open(&two)));
    }

    #[test]
    fn hive_edit_takes_one_prompt_and_nothing_else() {
        let (_dir, path) = written("x");
        let arg = path.clone().into_os_string();
        let path = path.to_str().map(str::to_owned);
        assert_eq!(prompt(std::slice::from_ref(&arg)), path);
        assert_eq!(prompt(&[]), None);
        assert_eq!(prompt(&[arg.clone(), arg]), None);
        assert_eq!(prompt(&["/nonexistent/COMMIT_EDITMSG".into()]), None);
        assert_eq!(prompt(&["".into()]), None);
    }

    fn split(value: &str) -> Vec<OsString> {
        words(OsStr::new(value))
    }

    #[test]
    fn an_editor_is_split_as_a_shell_does_but_nothing_is_expanded() {
        assert_eq!(split("vim"), ["vim"]);
        assert_eq!(split("  code\t--wait "), ["code", "--wait"]);
        assert_eq!(
            split(r#"'/My Apps/ed' "a \"b\" 'c'" d\ e ''"#),
            ["/My Apps/ed", r#"a "b" 'c'"#, "d e", ""]
        );
        assert_eq!(split(r"'a\b'"), [r"a\b"]);
        assert_eq!(split("$HOME/x;ls `y`"), ["$HOME/x;ls", "`y`"]);
        assert_eq!(split(" "), [""; 0]);
        // Left open: up to the end.
        assert_eq!(split("'a b"), ["a b"]);
        assert_eq!(split("a\\"), ["a"]);
        // The path of a program that is there, with a space.
        let dir = tempfile::tempdir().unwrap();
        let editor = dir.path().join("my editor");
        assert_eq!(words(editor.as_os_str()).len(), 2);
        std::fs::write(&editor, "").unwrap();
        assert_eq!(words(editor.as_os_str()), [editor.into_os_string()]);
    }

    /// [`own_editor`] with `vars` set, `editor` on `PATH` or not.
    fn chosen(vars: &[(&str, &str)], editor: bool) -> Vec<OsString> {
        let vars: HashMap<_, _> = vars.iter().copied().collect();
        let found = |name: &str| editor && name == "editor";
        own_editor(&|name| vars.get(name).map(Into::into), &found)
    }

    #[test]
    fn the_users_own_editor_is_what_the_program_would_have_used() {
        let hives = ("VISUAL", "/h/.hive/bin/hive-edit");
        let both = [hives, (USER_VISUAL, "code --wait"), ("EDITOR", "nano")];
        assert_eq!(chosen(&both, true), ["code", "--wait"]);
        assert_eq!(chosen(&both[..2], true), ["code", "--wait"]);
        assert_eq!(chosen(&[hives, ("EDITOR", "nano")], true), ["nano"]);
        // Run by hand, outside `claude`.
        assert_eq!(
            chosen(&[("VISUAL", "vim"), ("EDITOR", "nano")], true),
            ["vim"]
        );
        // Set to nothing is not set; Hive's own never runs itself, however it is named.
        let loops = [hives, (USER_VISUAL, " "), ("EDITOR", "'/x y/hive' edit")];
        let default = ["vi", "editor"][usize::from(cfg!(target_os = "linux"))];
        assert_eq!(chosen(&loops, true), [default]);
        assert_eq!(chosen(&loops, false), ["vi"]);
        assert_eq!(
            chosen(&[("EDITOR", "hive agents")], false),
            ["hive", "agents"]
        );
        assert_eq!(chosen(&[("EDITOR", "ed edit")], false), ["ed", "edit"]);
    }

    /// What the user's own editor is run with: its words, and the variables changed for it.
    fn run_with(vars: &[(&str, &str)]) -> (Vec<OsString>, Vec<(OsString, Option<OsString>)>) {
        let vars: HashMap<_, _> = vars.iter().copied().collect();
        let args = ["+3".into(), "a b".into()];
        let command = own_command(
            &|name| vars.get(name).map(Into::into),
            &|_: &str| false,
            &args,
        );
        let words = std::iter::once(command.get_program()).chain(command.get_args());
        let envs = command.get_envs();
        (
            words.map(OsStr::to_owned).collect(),
            envs.map(|(name, value)| (name.to_owned(), value.map(OsStr::to_owned)))
                .collect(),
        )
    }

    #[test]
    fn the_users_own_editor_gets_the_arguments_and_their_visual_back() {
        let hives = ("VISUAL", "hive-edit");
        let (words, envs) = run_with(&[hives, (USER_VISUAL, "code --wait")]);
        assert_eq!(words, ["code", "--wait", "+3", "a b"]);
        let back = ("VISUAL".into(), Some("code --wait".into()));
        assert_eq!(envs, [(USER_VISUAL.into(), None), back]);
        // None of their own: `VISUAL` goes.
        let (words, envs) = run_with(&[hives, ("EDITOR", "nano")]);
        assert_eq!(words, ["nano", "+3", "a b"]);
        let gone = [(USER_VISUAL.into(), None), ("VISUAL".into(), None)];
        assert_eq!(envs, gone);
        // Not Hive's: left as it is.
        assert_eq!(run_with(&[("VISUAL", "vim")]).1, []);
    }

    #[test]
    fn the_users_visual_comes_back_only_in_place_of_hives() {
        let of = |vars: &[(&str, &str)]| {
            let vars: HashMap<_, _> = vars.iter().copied().collect();
            user_visual(&|name| vars.get(name).map(Into::into))
        };
        assert_eq!(of(&[]), None);
        assert_eq!(of(&[("VISUAL", "vim"), (USER_VISUAL, "x")]), None);
        let hives = ("VISUAL", "hive-edit");
        assert_eq!(of(&[hives]), Some(None));
        assert_eq!(of(&[hives, (USER_VISUAL, "")]), Some(None));
        assert_eq!(of(&[hives, (USER_VISUAL, "vim")]), Some(Some("vim".into())));
        let mut set = Vec::new();
        restore(Some("vim".into()), |name, value| {
            set.push((name.to_owned(), value));
        });
        let expected = [
            ("VISUAL".to_owned(), Some("vim".into())),
            (USER_VISUAL.to_owned(), None),
        ];
        assert_eq!(set, expected);
    }

    /// What `ask` makes of a service answering `answer`, which then sends `after` and closes.
    async fn asked(answer: Vec<Control>, after: Vec<Control>) -> bool {
        let (client, server) = tokio::io::duplex(1 << 16);
        let service = tokio::spawn(async move {
            let (read, write) = tokio::io::split(server);
            let mut reader = FramedRead::new(read, FrameCodec);
            let mut writer = FramedWrite::new(write, FrameCodec);
            let hello = reader.next().await.unwrap().unwrap().to_control().unwrap();
            assert_eq!(hello, Control::hello(Role::Hook, VERSION));
            let frame = reader.next().await.unwrap().unwrap();
            assert_eq!(frame.channel, 7);
            let path = "/p".to_owned();
            assert_eq!(frame.to_control().unwrap(), Control::EditPrompt { path });
            for message in answer.into_iter().chain(after) {
                // The client may be gone already.
                let _ = writer.send(Frame::control(0, &message)).await;
            }
        });
        let reader = ask(client, 7, "/p".into()).await;
        let shown = reader.is_some();
        if let Some(mut reader) = reader {
            let wait = Duration::from_secs(5);
            tokio::time::timeout(wait, closed(&mut reader))
                .await
                .unwrap();
        }
        service.await.unwrap();
        shown
    }

    fn welcome() -> Control {
        Control::Welcome {
            version: VERSION.into(),
            distro: None,
            warning: None,
            you: None,
            shared: false,
        }
    }

    #[tokio::test]
    async fn the_prompt_is_waited_for_until_it_closes_or_the_service_is_gone() {
        let shown = || vec![welcome(), Control::PromptShown];
        let closed = Control::PromptClosed { prompt: "1".into() };
        assert!(asked(shown(), vec![Control::PromptShown, closed]).await);
        assert!(asked(shown(), vec![]).await);
        // Refused, or a service of another version: not shown.
        let message = "no".to_owned();
        assert!(!asked(vec![welcome(), Control::Error { message }], vec![]).await);
        let other = Control::VersionMismatch {
            protocol: 1,
            version: "0".into(),
            terminals: None,
        };
        assert!(!asked(vec![other, Control::PromptShown], vec![]).await);
        assert!(!asked(vec![welcome()], vec![]).await);
    }

    #[tokio::test]
    async fn the_wait_ends_once_claude_is_gone() {
        let left = std::cell::Cell::new(3);
        let there = || {
            left.set(left.get() - 1);
            left.get() > 0
        };
        let wait = Duration::from_secs(5);
        let gone = gone(there, Duration::from_millis(1));
        tokio::time::timeout(wait, gone).await.unwrap();
        assert_eq!(left.get(), 0);
    }
}

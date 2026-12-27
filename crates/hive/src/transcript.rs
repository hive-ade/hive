//! An agent's transcript, the JSONL conversation Claude Code writes (`transcript_path` in its
//! hook payloads): its tokens (6.9) and whether it ends on an interrupt. Transcripts are only
//! read, never written. What its hooks say it runs with (36.18) is kept here too, beside the
//! model its transcript gives.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use hive_protocol::{AgentEvent, Control, Effort, EventKind, ListedUsage};
use serde_json::Value;

use crate::paths::canonical;
use crate::running::{self, Running};

/// Most bytes read at once: the tail at the first read, then the new bytes of each read.
const READ_LIMIT: u64 = 8_388_608; // 8 MiB
/// Longest `transcript_path` kept from a hook payload.
const PATH_LIMIT: usize = 4096;

/// The agent's transcript from a hook payload's `transcript_path`, when it is an absolute
/// `.jsonl` path of reasonable length. Where it points is checked when it is read.
pub fn transcript_path(raw: &Value) -> Option<PathBuf> {
    let path = raw.get("transcript_path")?.as_str()?;
    let path = Path::new(path);
    (path.as_os_str().len() <= PATH_LIMIT
        && path.is_absolute()
        && path.extension().is_some_and(|e| e == "jsonl"))
    .then(|| path.to_owned())
}

/// Opens `path` only when, links resolved, it is a regular file inside one of `roots` (every
/// Claude account's projects folder, 12.2).
pub(crate) fn open_inside(roots: &[PathBuf], path: &Path) -> io::Result<File> {
    let real = canonical(path)?;
    let inside = |root: &PathBuf| canonical(root).is_ok_and(|root| real.starts_with(root));
    if !roots.iter().any(inside) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the transcript is outside Claude's projects folder",
        ));
    }
    // Checked before opening: opening a FIFO would block the service until a writer came.
    // ponytail: a swap between this check and the open needs write access to Claude's
    // folder (the same user); open with O_NONBLOCK | O_NOFOLLOW if that ever matters.
    if !real.metadata()?.is_file() {
        return Err(io::Error::other("the transcript is not a file"));
    }
    File::open(&real)
}

/// The whole lines of the transcript at `path` (inside `roots`) written since `offset`, from at
/// most its last [`READ_LIMIT`] bytes, read one at a time; and whether it is read again from its
/// start because it shrank. `offset` moves past each line taken. A transcript not written yet
/// has no lines.
fn lines_since<'a>(
    roots: &[PathBuf],
    path: &Path,
    offset: &'a mut u64,
) -> io::Result<(bool, impl Iterator<Item = Vec<u8>> + use<'a>)> {
    let mut reader = None;
    let mut restarted = false;
    match open_inside(roots, path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        file => {
            let mut file = file?;
            let len = file.metadata()?.len();
            restarted = len < *offset;
            if restarted {
                *offset = 0;
            }
            let start = (*offset).max(len.saturating_sub(READ_LIMIT));
            file.seek(SeekFrom::Start(start))?;
            *offset = start;
            reader = Some(BufReader::new(file.take(READ_LIMIT)));
        }
    }
    let mut line = Vec::new();
    let lines = std::iter::from_fn(move || {
        let reader = reader.as_mut()?;
        reader.read_until(b'\n', &mut line).ok()?;
        if !line.ends_with(b"\n") {
            // A line still being written waits for the next read; one longer than the limit
            // is skipped (what is left of it does not parse).
            if line.len() as u64 == READ_LIMIT {
                *offset += READ_LIMIT;
            }
            return None;
        }
        *offset += line.len() as u64;
        Some(std::mem::take(&mut line))
    });
    // Each line takes at least a byte, so the limit bounds them.
    Ok((restarted, lines.take(READ_LIMIT as usize)))
}

/// Largest token count taken from one usage field; a larger one counts as 0.
pub(crate) const TOKEN_LIMIT: u64 = 100_000_000;
/// The usual context window, assumed for a model whose window is not known.
pub const CONTEXT_LIMIT: u64 = 200_000;
/// The long context window.
pub const LONG_CONTEXT_LIMIT: u64 = 1_000_000;
/// Models whose window is 1M without the `[1m]` suffix, by model id prefix: Claude Code
/// 2.1.283's `result.modelUsage` gave 1M for a plain `claude-opus-5-5` and `claude-sonnet-5`
/// (200k for `claude-haiku-4-5-20251001`), and the models overview gives 1M as the default
/// window of the Opus 5 and Fable/Mythos 5 families. Opus/Sonnet 4.x are left to the growth
/// rule: Claude Code has run them at 200k unless asked for `[1m]`.
const LONG_MODELS: [&str; 4] = [
    "claude-opus-5",
    "claude-sonnet-5",
    "claude-fable-5",
    "claude-mythos-5",
];
/// Longest message id remembered.
const MESSAGE_ID_LIMIT: usize = 128;

/// A conversation's tokens, from the `message.usage` of its assistant records.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tokens {
    /// The context of the last turn: its input, cache writes and cache reads.
    pub context: u64,
    /// Output tokens of the whole conversation.
    pub output: u64,
    /// The context went past [`CONTEXT_LIMIT`] once.
    long: bool,
    /// The model of the last counted message (`message.model`, never with a `[1m]` suffix).
    model: Option<String>,
    /// The last counted message's id and output: Claude writes a message's content blocks as
    /// separate records repeating its usage, so a message is counted once.
    last: Option<(String, u64)>,
}

impl Tokens {
    /// Counts a transcript record: an assistant message with a usage, outside a subagent's
    /// sidechain. Fields that are missing, not numbers or over [`TOKEN_LIMIT`] count as 0; a
    /// usage without context (an API error) is left out.
    pub fn add(&mut self, record: &Value) {
        let sidechain = record.get("isSidechain").and_then(Value::as_bool) == Some(true);
        if record.get("type").and_then(Value::as_str) != Some("assistant") || sidechain {
            return;
        }
        let Some(usage) = record.pointer("/message/usage") else {
            return;
        };
        let count = |key: &str| {
            let n = usage.get(key).and_then(Value::as_u64);
            n.filter(|&n| n <= TOKEN_LIMIT).unwrap_or(0)
        };
        let context = count("input_tokens")
            + count("cache_creation_input_tokens")
            + count("cache_read_input_tokens");
        if context == 0 {
            return;
        }
        self.context = context;
        self.long |= context > CONTEXT_LIMIT;
        let model = record.pointer("/message/model").and_then(Value::as_str);
        if let Some(model) = model.and_then(running::model) {
            self.model = Some(model);
        }
        let output = count("output_tokens");
        let id = record.pointer("/message/id").and_then(Value::as_str);
        match (&mut self.last, id.filter(|id| id.len() <= MESSAGE_ID_LIMIT)) {
            (Some((last, counted)), Some(id)) if last == id => {
                self.output = self.output - *counted + output;
                *counted = output;
            }
            (last, id) => {
                self.output += output;
                *last = id.map(|id| (id.to_owned(), output));
            }
        }
    }

    /// The context window guessed for `model`: the one known by its name ([`window_of`]), else
    /// [`CONTEXT_LIMIT`]; at least 1M once the context went past 200k.
    fn limit(&self, model: Option<&str>) -> u64 {
        let window = model.and_then(window_of);
        let window = window.unwrap_or(CONTEXT_LIMIT);
        match self.long {
            true => window.max(LONG_CONTEXT_LIMIT),
            false => window,
        }
    }
}

/// The window of `model` when it is known from its id: 1M for a `[1m]` variant or a model of
/// [`LONG_MODELS`]; the transcripts do not carry it, nor do hook payloads before 2.1.345.
fn window_of(model: &str) -> Option<u64> {
    let long = model.ends_with("[1m]") || LONG_MODELS.iter().any(|m| model.starts_with(m));
    long.then_some(LONG_CONTEXT_LIMIT)
}

/// A hook's model id as a transcript writes it: without the `[1m]` suffix.
fn plain(model: &str) -> &str {
    model.trim_end_matches("[1m]")
}

/// An agent's token usage, read from its transcript as it grows.
#[derive(Debug, Default)]
pub struct Usage {
    /// An event said the transcript grew, or the last read found a context its window cannot
    /// hold: it is read on the next tick.
    pub due: bool,
    /// Up to where the transcript was read (always the end of a line).
    offset: u64,
    tokens: Tokens,
    /// The model its hooks last named and, once they gave it, that model's exact window (36.18).
    told: Option<(String, Option<u64>)>,
    /// The effort its hooks last gave.
    effort: Option<Effort>,
    /// A hook named a model the transcript has not come to yet: its next change of model is that.
    ahead: bool,
    /// The transcript changed its model and no hook has named one since.
    behind: bool,
    /// What the app was last sent.
    sent: Option<Sent>,
    /// Read once: what was there before the agent was detected is not news.
    primed: bool,
    /// The last read ended the main conversation on an interrupt (see [`Usage::interrupted`]).
    interrupted: bool,
}

/// What an `agent_usage` says.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Sent {
    context: u64,
    limit: u64,
    output: u64,
    model: Option<String>,
    effort: Option<Effort>,
}

impl Usage {
    /// Keeps what an `event` of the agent itself says it runs with (36.18), for the next read. A
    /// window is its model's: another model has none until its own comes, and one that comes
    /// without a model is no one's.
    pub fn follow(&mut self, event: &AgentEvent) {
        let said = Running::of(&event.raw);
        // The turn is over and no hook of it named the model its transcript went to.
        let over = matches!(
            event.kind,
            EventKind::PromptSubmitted | EventKind::TurnFailed { .. }
        );
        if over {
            self.forget_behind();
        }
        self.effort = running::effort_after(event, said.effort, self.effort);
        let was_behind = self.behind;
        self.behind &= said.model.is_none() && said.effort.is_none();
        let Some(model) = said.model else { return };
        let name = Some(plain(&model));
        if self.told_name() != name {
            // One the transcript came to first is caught up with, not ahead of it.
            self.ahead = !was_behind && self.tokens.model.as_deref() != name;
        }
        let known = self.told.take().filter(|(told, _)| *told == model);
        let window = said.window.or(known.and_then(|(_, window)| window));
        self.told = Some((model, window));
    }

    /// The name of the model the hooks last named, as a transcript writes it.
    fn told_name(&self) -> Option<&str> {
        self.told.as_ref().map(|(model, _)| plain(model))
    }

    /// The transcript's model may have changed from `before`. When a hook named a model ahead of
    /// it, this is that one, however each writes its name; else the hooks' word is behind, unless
    /// it is this very model. It still stands: a hook of the same turn mostly follows.
    fn moved(&mut self, before: Option<&str>) {
        let now = self.tokens.model.as_deref();
        if now == before {
            return;
        }
        self.behind = before.is_some() && !self.ahead && self.told_name() != now;
        self.ahead = false;
    }

    /// The turn ended with the hooks behind the transcript (one of text alone cut short after
    /// `/model` sends no hook that names it): what they said is of the model before.
    fn forget_behind(&mut self) {
        if std::mem::take(&mut self.behind) {
            self.told = None;
            self.effort = None;
        }
    }

    /// The exact window of the hooks' model, when they gave it.
    fn exact(&self) -> Option<u64> {
        self.told.as_ref().and_then(|(_, window)| *window)
    }

    /// Whether the context read cannot be in the exact window: it is still the one of the model
    /// before, whose next record is not written yet.
    fn overflows(&self) -> bool {
        self.exact().is_some_and(|w| self.tokens.context > w)
    }

    /// The model it runs, its hooks' before its transcript's, and its context window: exact when
    /// a hook gave it and it holds the context, else guessed from the model ([`Tokens::limit`]).
    fn running(&self) -> (Option<&String>, u64) {
        let told = self.told.as_ref().map(|(model, _)| model);
        let model = told.or(self.tokens.model.as_ref());
        let exact = self.exact().filter(|_| !self.overflows());
        let guess = || self.tokens.limit(model.map(String::as_str));
        (model, exact.unwrap_or_else(guess))
    }

    /// Reads what the transcript at `path` (inside `roots`) gained and returns the agent's new
    /// `agent_usage` when it changed. At first only the last [`READ_LIMIT`] bytes are read,
    /// so the output of a longer transcript's start is not counted.
    pub fn read(&mut self, id: &str, roots: &[PathBuf], path: &Path) -> Option<Control> {
        self.due = false;
        let (restarted, lines) = lines_since(roots, path, &mut self.offset).ok()?;
        let before = self.tokens.model.clone();
        if restarted {
            self.tokens = Tokens::default();
        }
        let mut end = None;
        for line in lines {
            if let Ok(record) = serde_json::from_slice::<Value>(&line) {
                self.tokens.add(&record);
                end = crate::sessions::ending_of(&record).or(end);
            }
        }
        self.interrupted = self.primed && end == Some(crate::sessions::Ending::Interrupted);
        self.primed = true;
        self.moved(before.as_deref());
        if self.interrupted {
            self.forget_behind();
        }
        // The record that corrects it may come with no event after it: read again until it does.
        self.due = self.overflows();
        let (model, limit) = self.running();
        let now = Sent {
            context: self.tokens.context,
            limit,
            output: self.tokens.output,
            model: model.cloned(),
            effort: self.effort,
        };
        if now.context == 0 || self.sent.as_ref() == Some(&now) {
            return None;
        }
        self.sent = Some(now);
        self.message(id)
    }

    /// Whether the lines the last read found, after the first read, end the main conversation
    /// on the user's interrupt (`[Request interrupted by user…]`) or on a declined tool call;
    /// answered once.
    pub fn interrupted(&mut self) -> bool {
        std::mem::take(&mut self.interrupted)
    }

    /// The last tokens sent, for `hive agents` (28.10).
    pub fn listed(&self) -> Option<ListedUsage> {
        let sent = self.sent.as_ref()?;
        Some(ListedUsage {
            context_tokens: sent.context,
            context_limit: sent.limit,
            output_tokens: sent.output,
        })
    }

    /// The last `agent_usage` sent, for a newly connected app.
    pub fn message(&self, id: &str) -> Option<Control> {
        let sent = self.sent.clone()?;
        Some(Control::AgentUsage {
            id: id.to_owned(),
            context_tokens: sent.context,
            context_limit: sent.limit,
            output_tokens: sent.output,
            model: sent.model,
            effort: sent.effort,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::json;
    use std::io::Write;

    impl Tokens {
        /// The window guessed for its own model.
        fn guess(&self) -> u64 {
            self.limit(self.model.as_deref())
        }
    }

    fn line(record: Value) -> String {
        format!("{record}\n")
    }

    #[test]
    fn transcript_path_must_be_an_absolute_jsonl_path() {
        let root = if cfg!(windows) { r"C:\" } else { "/" };
        let path = |p: &str| transcript_path(&json!({ "transcript_path": p }));
        let at = |p: &str| format!("{root}{p}");
        assert_eq!(
            path(&at("c/p/s.jsonl")),
            Some(PathBuf::from(at("c/p/s.jsonl")))
        );
        assert_eq!(path("c/p/s.jsonl"), None);
        assert_eq!(path(&at("c/p/s.json")), None);
        assert_eq!(
            path(&at(&format!("{}.jsonl", "a".repeat(PATH_LIMIT)))),
            None
        );
        let longest = at(&format!(
            "{}.jsonl",
            "a".repeat(PATH_LIMIT - 6 - root.len())
        ));
        assert_eq!(path(&longest), Some(PathBuf::from(&longest)));
        assert_eq!(transcript_path(&json!({ "transcript_path": 1 })), None);
        assert_eq!(transcript_path(&json!({})), None);
    }

    struct Fixture {
        _dir: tempfile::TempDir,
        root: PathBuf,
        log: PathBuf,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("projects");
        let log = root.join("p/s.jsonl");
        std::fs::create_dir_all(log.parent().unwrap()).unwrap();
        Fixture {
            _dir: dir,
            root,
            log,
        }
    }

    fn append(path: &Path, text: &str) {
        let mut file = File::options()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        file.write_all(text.as_bytes()).unwrap();
    }

    fn said(text: &str) -> String {
        line(json!({"type": "user", "message": {"content": text}}))
    }

    /// The lines [`lines_since`] takes, joined, and whether it restarted.
    fn read_lines(roots: &[PathBuf], path: &Path, offset: &mut u64) -> io::Result<(Vec<u8>, bool)> {
        let (restarted, lines) = lines_since(roots, path, offset)?;
        Ok((lines.flatten().collect(), restarted))
    }

    /// What [`read_lines`] returns, with its bytes as text.
    fn lines(f: &Fixture, offset: &mut u64) -> io::Result<(String, bool)> {
        let (bytes, restarted) = read_lines(std::slice::from_ref(&f.root), &f.log, offset)?;
        Ok((String::from_utf8(bytes).unwrap(), restarted))
    }

    #[test]
    fn whole_lines_are_read_as_the_transcript_grows() {
        let f = fixture();
        let mut offset = 0;
        // Not written yet: no lines.
        assert_eq!(lines(&f, &mut offset).unwrap(), (String::new(), false));
        append(&f.log, &said("one"));
        assert_eq!(lines(&f, &mut offset).unwrap(), (said("one"), false));
        // Read up to the end of the line, its line end included.
        assert_eq!(offset, said("one").len() as u64);
        assert_eq!(lines(&f, &mut offset).unwrap(), (String::new(), false));
        // A line still being written waits for its end.
        let two = said("two");
        append(&f.log, &two[..5]);
        assert_eq!(lines(&f, &mut offset).unwrap(), (String::new(), false));
        append(&f.log, &two[5..]);
        assert_eq!(lines(&f, &mut offset).unwrap(), (two, false));
        // A rewritten, shorter transcript is read again from its start.
        std::fs::write(&f.log, said("new")).unwrap();
        assert_eq!(lines(&f, &mut offset).unwrap(), (said("new"), true));
    }

    #[test]
    fn a_big_transcript_is_read_from_its_last_bytes() {
        let f = fixture();
        // A line longer than the read limit, then a short one: the long one is skipped.
        let filler = "x".repeat(READ_LIMIT as usize);
        append(&f.log, &format!("{}{}", said(&filler), said("last")));
        let mut offset = 0;
        let (text, _) = lines(&f, &mut offset).unwrap();
        assert!(text.ends_with(&said("last")));
        assert!(!text.contains(&said(&filler)));
        // The tail of a line longer than the limit, with no line end, is skipped at once.
        let before = offset;
        append(&f.log, &"y".repeat(READ_LIMIT as usize));
        lines(&f, &mut offset).unwrap();
        assert_eq!(offset, before + READ_LIMIT);
        append(&f.log, &format!("\n{}", said("after")));
        let (text, _) = lines(&f, &mut offset).unwrap();
        assert!(text.ends_with(&said("after")));
    }

    #[test]
    fn a_transcript_longer_than_the_limit_is_counted_from_its_last_lines() {
        let f = fixture();
        // Lines of 1 KiB, one output token each, 16 more than the limit holds.
        const SIZE: usize = 1024;
        let kept = READ_LIMIT as usize / SIZE;
        let spent = |n: usize| {
            let record = turn(
                Some(&format!("m{n}")),
                json!({"input_tokens": 10, "output_tokens": 1}),
            );
            format!("{:<width$}\n", record.to_string(), width = SIZE - 1)
        };
        let text: String = (0..kept + 16).map(spent).collect();
        append(&f.log, &text);
        let mut usage = Usage::default();
        let message = usage.read("s", std::slice::from_ref(&f.root), &f.log);
        assert_eq!(
            message,
            Some(Control::AgentUsage {
                id: "s".into(),
                context_tokens: 10,
                context_limit: CONTEXT_LIMIT,
                output_tokens: kept as u64,
                model: None,
                effort: None,
            })
        );
        assert_eq!(usage.offset, text.len() as u64);
    }

    #[cfg(unix)]
    #[test]
    fn only_a_file_inside_the_root_is_read() {
        let f = fixture();
        let error = |offset: &mut u64| lines(&f, offset).unwrap_err().to_string();
        let outside = f.root.parent().unwrap().join("secret.jsonl");
        std::fs::write(&outside, said("secret")).unwrap();
        std::os::unix::fs::symlink(&outside, &f.log).unwrap();
        assert_eq!(
            error(&mut 0),
            "the transcript is outside Claude's projects folder"
        );
        // A folder is not a transcript.
        std::fs::remove_file(&f.log).unwrap();
        std::fs::create_dir(&f.log).unwrap();
        assert_eq!(error(&mut 0), "the transcript is not a file");
        // Nor is a FIFO, which is refused without being opened (that would block).
        std::fs::remove_dir(&f.log).unwrap();
        let made = std::process::Command::new("mkfifo").arg(&f.log).status();
        assert!(made.unwrap().success());
        assert_eq!(error(&mut 0), "the transcript is not a file");
        std::fs::remove_file(&f.log).unwrap();
        // A root that is gone holds nothing; any other root holding it will do (12.2).
        append(&f.log, &said("x"));
        let gone = PathBuf::from("/nope");
        let rootless = read_lines(std::slice::from_ref(&gone), &f.log, &mut 0);
        assert_eq!(
            rootless.unwrap_err().to_string(),
            "the transcript is outside Claude's projects folder"
        );
        let both = read_lines(&[gone, f.root.clone()], &f.log, &mut 0).unwrap();
        assert_eq!(both, (said("x").into_bytes(), false));
        assert_eq!(lines(&f, &mut 0).unwrap(), (said("x"), false));
    }

    fn turn(id: Option<&str>, usage: Value) -> Value {
        json!({"type": "assistant", "message": {"id": id, "usage": usage}})
    }

    fn counted(records: &[Value]) -> Tokens {
        let mut tokens = Tokens::default();
        for record in records {
            tokens.add(record);
        }
        tokens
    }

    #[test]
    fn tokens_are_the_last_context_and_every_output() {
        let usage = |input: u64, output: u64| {
            json!({"input_tokens": input, "cache_creation_input_tokens": 2,
                   "cache_read_input_tokens": 3, "output_tokens": output})
        };
        let tokens = counted(&[
            turn(Some("m1"), usage(10, 1)),
            // The same message's next content block repeats (and updates) its usage.
            turn(Some("m1"), usage(10, 4)),
            turn(Some("m2"), usage(20, 3)),
            // Not counted: a user record, a subagent's, one without usage, an API error.
            json!({"type": "user", "message": {"usage": usage(1, 1)}}),
            json!({"type": "assistant", "isSidechain": true, "message": {"usage": usage(1, 1)}}),
            json!({"type": "assistant", "message": {}}),
            turn(Some("m3"), json!({"input_tokens": 0, "output_tokens": 9})),
        ]);
        assert_eq!((tokens.context, tokens.output), (25, 7));
        // Without an id, every record counts.
        let tokens = counted(&[turn(None, usage(1, 1)), turn(None, usage(1, 1))]);
        assert_eq!(tokens.output, 2);
        // Ids too long are not remembered.
        let long = "i".repeat(MESSAGE_ID_LIMIT + 1);
        let tokens = counted(&[
            turn(Some(&long), usage(1, 1)),
            turn(Some(&long), usage(1, 1)),
        ]);
        assert_eq!(tokens.output, 2);
        let longest = "i".repeat(MESSAGE_ID_LIMIT);
        let tokens = counted(&[
            turn(Some(&longest), usage(1, 1)),
            turn(Some(&longest), usage(1, 1)),
        ]);
        assert_eq!(tokens.output, 1);
    }

    #[test]
    fn tokens_ignore_fields_out_of_bounds() {
        let tokens = counted(&[turn(
            Some("m"),
            json!({"input_tokens": TOKEN_LIMIT, "cache_read_input_tokens": TOKEN_LIMIT + 1,
                   "cache_creation_input_tokens": -1, "output_tokens": "5"}),
        )]);
        assert_eq!((tokens.context, tokens.output), (TOKEN_LIMIT, 0));
    }

    #[test]
    fn the_context_limit_grows_once_the_context_passed_it() {
        let context = |n: u64| turn(None, json!({"input_tokens": n}));
        let at = counted(&[context(CONTEXT_LIMIT)]);
        assert_eq!(at.guess(), CONTEXT_LIMIT);
        let past = counted(&[context(CONTEXT_LIMIT + 1), context(10)]);
        assert_eq!((past.context, past.guess()), (10, LONG_CONTEXT_LIMIT));
        // A 1M model stays at 1M.
        let long = counted(&[by("claude-opus-5", CONTEXT_LIMIT + 1)]);
        assert_eq!(long.guess(), LONG_CONTEXT_LIMIT);
    }

    fn by(model: &str, input: u64) -> Value {
        json!({"type": "assistant", "message": {"model": model, "usage": {"input_tokens": input}}})
    }

    #[test]
    fn the_context_limit_is_the_window_of_the_sessions_model() {
        // Claude Code 2.1.283: an Opus 5.5 session at 52.9k is 5% of 1M, a Haiku one 200k.
        let opus = counted(&[by("claude-opus-5-5", 52_900)]);
        assert_eq!(opus.guess(), LONG_CONTEXT_LIMIT);
        assert_eq!(opus.context * 100 / opus.guess(), 5);
        let haiku = counted(&[by("claude-haiku-4-5-20251001", 52_900)]);
        assert_eq!(haiku.guess(), CONTEXT_LIMIT);
        // The last counted message's model; a synthetic one without context is not counted.
        let switched = counted(&[
            by("claude-haiku-4-5-20251001", 10),
            by("claude-sonnet-5", 10),
            by("<synthetic>", 0),
        ]);
        assert_eq!(switched.guess(), LONG_CONTEXT_LIMIT);
        // An id too long is not kept.
        let long = format!("claude-opus-5-{}", "x".repeat(MESSAGE_ID_LIMIT));
        let unknown = counted(&[by("claude-opus-5", 10), by(&long, 10)]);
        assert_eq!(unknown.guess(), LONG_CONTEXT_LIMIT);
        let longest = format!("claude-haiku-{}", "x".repeat(MESSAGE_ID_LIMIT - 13));
        let kept = counted(&[by("claude-opus-5", 10), by(&longest, 10)]);
        assert_eq!(kept.guess(), CONTEXT_LIMIT);
    }

    #[test]
    fn windows_are_known_by_name() {
        // 1M for a `[1m]` variant and the long models, unknown otherwise.
        assert_eq!(window_of("claude-opus-5-5[1m]"), Some(LONG_CONTEXT_LIMIT));
        assert_eq!(window_of("claude-sonnet-4-6[1m]"), Some(LONG_CONTEXT_LIMIT));
        for model in [
            "claude-opus-5",
            "claude-sonnet-5",
            "claude-fable-5-1",
            "claude-mythos-5",
        ] {
            assert_eq!(window_of(model), Some(LONG_CONTEXT_LIMIT), "{model}");
        }
        assert_eq!(window_of("claude-sonnet-4-6"), None);
        assert_eq!(window_of("claude-haiku-4-5-20251001"), None);
    }

    #[test]
    fn usage_is_read_as_the_transcript_grows() {
        let f = fixture();
        let usage = |context_tokens, context_limit, output_tokens| {
            Some(Control::AgentUsage {
                id: "s".into(),
                context_tokens,
                context_limit,
                output_tokens,
                model: None,
                effort: None,
            })
        };
        let spent = |id: &str, input: u64, output: u64| {
            line(turn(
                Some(id),
                json!({"input_tokens": input, "output_tokens": output}),
            ))
        };
        let mut agent = Usage {
            due: true,
            ..Usage::default()
        };
        let read = |agent: &mut Usage| agent.read("s", std::slice::from_ref(&f.root), &f.log);
        // Not written yet, then no usage yet: nothing to send.
        assert_eq!(read(&mut agent), None);
        assert!(!agent.due);
        append(&f.log, &said("hi"));
        assert_eq!(read(&mut agent), None);
        assert_eq!(agent.message("s"), None);
        assert_eq!(agent.listed(), None);
        append(&f.log, &spent("m1", 100, 5));
        assert_eq!(read(&mut agent), usage(100, CONTEXT_LIMIT, 5));
        assert_eq!(agent.message("s"), usage(100, CONTEXT_LIMIT, 5));
        // Unchanged: nothing is sent again.
        append(&f.log, &spent("m2", 100, 0));
        assert_eq!(read(&mut agent), None);
        // A line that is not JSON is skipped; the ones after it still count.
        append(&f.log, "not json\n");
        append(&f.log, &spent("m2b", 120, 0));
        assert_eq!(read(&mut agent), usage(120, CONTEXT_LIMIT, 5));
        let listed = ListedUsage {
            context_tokens: 120,
            context_limit: CONTEXT_LIMIT,
            output_tokens: 5,
        };
        assert_eq!(agent.listed(), Some(listed));
        // A line still being written waits for its end.
        let next = spent("m3", 300_000, 2);
        append(&f.log, &next[..9]);
        assert_eq!(read(&mut agent), None);
        append(&f.log, &next[9..]);
        assert_eq!(read(&mut agent), usage(300_000, LONG_CONTEXT_LIMIT, 7));
        // A rewritten, shorter transcript is counted again from its start.
        std::fs::write(&f.log, spent("m4", 50, 1)).unwrap();
        assert_eq!(read(&mut agent), usage(50, CONTEXT_LIMIT, 1));
        assert_eq!(read(&mut agent), None);
        // Outside the root, nothing is read.
        let mut outside = Usage::default();
        assert_eq!(outside.read("s", &["/nope".into()], &f.log), None);
    }

    /// The hook call `name` of the agent itself, with what it runs with (36.18).
    fn told(usage: &mut Usage, name: &str, payload: Value) {
        use crate::adapter::{Adapter, ClaudeCode};
        usage.follow(&ClaudeCode.translate(name, None, payload));
    }

    /// What Claude Code 2.1.345 adds to a tool call.
    fn runs(model: &str, window: u64, effort: &str) -> Value {
        json!({"model": model, "context_window": {"context_window_size": window},
               "effort": {"level": effort}})
    }

    /// The window, the model and the effort an `agent_usage` says.
    type Runs = (u64, Option<String>, Option<Effort>);

    fn said_by(usage: &Control) -> Runs {
        let sent = serde_json::to_value(usage).unwrap();
        let effort = Effort::deserialize(&sent["effort"]).ok();
        let model = sent["model"].as_str().map(str::to_owned);
        (sent["context_limit"].as_u64().unwrap(), model, effort)
    }

    /// What the next read sends, when it sends a new usage.
    fn news(f: &Fixture, usage: &mut Usage) -> Option<Runs> {
        let read = usage.read("s", std::slice::from_ref(&f.root), &f.log);
        read.as_ref().map(said_by)
    }

    /// The runs of `model` with an exact or a guessed `window`.
    fn exact(model: &str, window: u64, effort: Option<Effort>) -> Option<Runs> {
        Some((window, Some(model.to_owned()), effort))
    }

    #[test]
    fn without_hook_fields_the_model_and_the_window_are_the_transcripts() {
        let f = fixture();
        let mut usage = Usage::default();
        append(&f.log, &line(by("claude-haiku-4-5", 10)));
        told(&mut usage, "PreToolUse", json!({}));
        let haiku = (CONTEXT_LIMIT, Some("claude-haiku-4-5".into()), None);
        assert_eq!(news(&f, &mut usage), Some(haiku));
        append(&f.log, &line(by("claude-opus-5", 10)));
        let opus = (LONG_CONTEXT_LIMIT, Some("claude-opus-5".into()), None);
        assert_eq!(news(&f, &mut usage), Some(opus));
        // Shown now, so cleaned.
        append(&f.log, &line(by("claude\u{202e}-x\n", 10)));
        let clean = (CONTEXT_LIMIT, Some("claude-x".into()), None);
        assert_eq!(news(&f, &mut usage), Some(clean));
    }

    #[test]
    fn a_hooks_model_and_exact_window_win_over_the_transcript_and_the_guess() {
        let f = fixture();
        let mut usage = Usage::default();
        // Past 200k the guess is 1M, and Opus 5's is 1M: the exact window overrides both.
        append(&f.log, &line(by("claude-opus-5", CONTEXT_LIMIT + 1)));
        told(
            &mut usage,
            "PreToolUse",
            runs("vendor/opus", 500_000, "high"),
        );
        let high = Some(Effort::High);
        assert_eq!(news(&f, &mut usage), exact("vendor/opus", 500_000, high));
        // Kept by what the app is sent again on a reload.
        let again = usage.message("s").as_ref().map(said_by);
        assert_eq!(again, exact("vendor/opus", 500_000, high));
        assert_eq!(usage.listed().unwrap().context_limit, 500_000);
        // The same again is no news; an absurd window leaves the one known.
        told(&mut usage, "PostToolUse", runs("vendor/opus", 0, "high"));
        assert_eq!(news(&f, &mut usage), None);
        // `/model` and `/effort` mid-session: the next hook says so. The window is the old
        // model's, so the new one's is guessed until its own comes.
        let mut switched = runs("claude-sonnet-4-6[1m]", 0, "max");
        told(&mut usage, "PreToolUse", switched.clone());
        let max = Some(Effort::Max);
        let sonnet = "claude-sonnet-4-6[1m]";
        assert_eq!(news(&f, &mut usage), exact(sonnet, LONG_CONTEXT_LIMIT, max));
        switched["context_window"] = json!({"context_window_size": 900_000});
        told(&mut usage, "PostToolUse", switched);
        assert_eq!(news(&f, &mut usage), exact(sonnet, 900_000, max));
        // A model without effort; a window without a model is no one's.
        told(&mut usage, "Stop", json!({"model": sonnet}));
        assert_eq!(news(&f, &mut usage), exact(sonnet, 900_000, None));
        let window = json!({"context_window": {"context_window_size": 7}});
        told(&mut usage, "Stop", window);
        assert_eq!(news(&f, &mut usage), None);
    }

    /// A smaller model's window, told before its first record is on disk, never shows the larger
    /// one's context as more than it holds, not even once the agent is idle.
    #[test]
    fn a_window_too_small_for_the_context_read_waits_for_its_models_record() {
        let f = fixture();
        let mut usage = Usage::default();
        append(&f.log, &line(by("claude-opus-5", 400_000)));
        told(&mut usage, "Stop", runs("claude-opus-5", 1_000_000, "high"));
        let high = Some(Effort::High);
        assert_eq!(
            news(&f, &mut usage),
            exact("claude-opus-5", LONG_CONTEXT_LIMIT, high)
        );
        assert!(!usage.due);
        // `/model`, a turn of text, its `Stop`; the tick comes before the record.
        told(&mut usage, "Stop", runs("claude-haiku-4-5", 200_000, "low"));
        let low = Some(Effort::Low);
        let guess = exact("claude-haiku-4-5", LONG_CONTEXT_LIMIT, low);
        assert_eq!(news(&f, &mut usage), guess);
        // No event comes any more: it stays due until the record does.
        assert!(usage.due);
        assert_eq!(news(&f, &mut usage), None);
        assert!(usage.due);
        append(&f.log, &line(by("claude-haiku-4-5", 200_000)));
        let full = exact("claude-haiku-4-5", 200_000, low);
        assert_eq!(news(&f, &mut usage), full);
        assert!(!usage.due);
    }

    #[test]
    fn a_hook_ahead_of_its_transcript_is_consumed_by_the_next_change_of_model() {
        let f = fixture();
        let mut usage = Usage::default();
        let high = Some(Effort::High);
        append(&f.log, &line(by("claude-opus-5", 10)));
        told(
            &mut usage,
            "Stop",
            runs("claude-opus-5[1m]", 900_000, "high"),
        );
        let opus = exact("claude-opus-5[1m]", 900_000, high);
        assert_eq!(news(&f, &mut usage), opus);
        // `/model`: the hook first, some reads, then the record, its id written another way.
        told(
            &mut usage,
            "PreToolUse",
            runs("vendor/haiku", 300_000, "high"),
        );
        let haiku = exact("vendor/haiku", 300_000, high);
        assert_eq!(news(&f, &mut usage), haiku);
        assert_eq!(news(&f, &mut usage), None);
        append(&f.log, &line(by("claude-haiku-4-5-20251001", 10)));
        assert_eq!(news(&f, &mut usage), None);
        // Even cut short there, it is the model running.
        append(&f.log, &said("[Request interrupted by user]"));
        assert_eq!(news(&f, &mut usage), None);
        // Consumed: the next change is not the hook's, once its turn is cut short.
        append(&f.log, &line(by("claude-sonnet-5", 10)));
        append(&f.log, &said("[Request interrupted by user]"));
        let sonnet = exact("claude-sonnet-5", LONG_CONTEXT_LIMIT, None);
        assert_eq!(news(&f, &mut usage), sonnet);
    }

    #[test]
    fn a_first_record_consumes_the_hook_before_it() {
        let f = fixture();
        let mut usage = Usage::default();
        told(
            &mut usage,
            "PreToolUse",
            runs("vendor/opus", 900_000, "high"),
        );
        assert_eq!(news(&f, &mut usage), None);
        append(&f.log, &line(by("claude-opus-5", 10)));
        append(&f.log, &said("[Request interrupted by user]"));
        let opus = exact("vendor/opus", 900_000, Some(Effort::High));
        assert_eq!(news(&f, &mut usage), opus);
        append(&f.log, &line(by("claude-haiku-4-5", 10)));
        append(&f.log, &said("[Request interrupted by user]"));
        let haiku = exact("claude-haiku-4-5", CONTEXT_LIMIT, None);
        assert_eq!(news(&f, &mut usage), haiku);
    }

    #[test]
    fn a_hook_naming_its_model_again_is_not_ahead_of_the_transcript() {
        let f = fixture();
        let mut usage = Usage::default();
        let esc = said("[Request interrupted by user]");
        append(&f.log, &line(by("claude-opus-5", 10)));
        news(&f, &mut usage);
        // One model written two ways: named again once consumed, it is ahead no more.
        let hook = || runs("vendor/x-1", 900_000, "high");
        told(&mut usage, "PreToolUse", hook());
        append(&f.log, &line(by("claude-x-1", 10)));
        let x = exact("vendor/x-1", 900_000, Some(Effort::High));
        assert_eq!(news(&f, &mut usage), x);
        told(&mut usage, "Stop", hook());
        append(&f.log, &format!("{}{esc}", line(by("claude-opus-5", 10))));
        let opus = exact("claude-opus-5", LONG_CONTEXT_LIMIT, None);
        assert_eq!(news(&f, &mut usage), opus);
        // The transcript back on the model the hooks named: they are right again.
        told(&mut usage, "Stop", runs("claude-opus-5", 900_000, "low"));
        let low = exact("claude-opus-5", 900_000, Some(Effort::Low));
        assert_eq!(news(&f, &mut usage), low);
        append(&f.log, &line(by("claude-haiku-4-5", 10)));
        assert_eq!(news(&f, &mut usage), None);
        append(&f.log, &format!("{}{esc}", line(by("claude-opus-5", 10))));
        assert_eq!(news(&f, &mut usage), None);
    }

    #[test]
    fn a_first_record_is_no_change_of_model() {
        let f = fixture();
        let mut usage = Usage::default();
        // An older Claude Code: the effort alone, before the first record.
        told(
            &mut usage,
            "PreToolUse",
            json!({"effort": {"level": "max"}}),
        );
        assert_eq!(news(&f, &mut usage), None);
        append(&f.log, &line(by("claude-opus-5", 10)));
        append(&f.log, &said("[Request interrupted by user]"));
        let opus = exact("claude-opus-5", LONG_CONTEXT_LIMIT, Some(Effort::Max));
        assert_eq!(news(&f, &mut usage), opus);
    }

    #[test]
    fn a_record_before_its_hook_leaves_what_the_hooks_said_until_that_hook() {
        let f = fixture();
        let mut usage = Usage::default();
        let high = Some(Effort::High);
        append(&f.log, &line(by("claude-opus-5", 10)));
        told(&mut usage, "Stop", runs("claude-opus-5", 1_000_000, "high"));
        let opus = exact("claude-opus-5", LONG_CONTEXT_LIMIT, high);
        assert_eq!(news(&f, &mut usage), opus);
        // Not the guess (200k) in between: nothing new is said.
        append(&f.log, &line(by("claude-x-1", 10)));
        assert_eq!(news(&f, &mut usage), None);
        told(
            &mut usage,
            "PreToolUse",
            runs("vendor/x-1", 1_000_000, "high"),
        );
        let x = exact("vendor/x-1", LONG_CONTEXT_LIMIT, high);
        assert_eq!(news(&f, &mut usage), x);
        // It caught up, so it is not ahead: a later change is not its own.
        append(&f.log, &line(by("claude-haiku-4-5", 10)));
        assert_eq!(news(&f, &mut usage), None);
        // The turn ends with no hook naming the model: the transcript's, its guess, no effort.
        let haiku = || exact("claude-haiku-4-5", CONTEXT_LIMIT, None);
        for end in ["StopFailure", "UserPromptSubmit"] {
            told(&mut usage, end, json!({}));
            assert_eq!(news(&f, &mut usage), haiku(), "{end}");
            // Put back as before: the hooks on Opus, the transcript moved to Haiku.
            append(&f.log, &line(by("claude-opus-5", 10)));
            told(&mut usage, "Stop", runs("claude-opus-5", 1_000_000, "high"));
            assert_eq!(
                news(&f, &mut usage),
                exact("claude-opus-5", 1_000_000, high)
            );
            append(&f.log, &line(by("claude-haiku-4-5", 10)));
            assert_eq!(news(&f, &mut usage), None);
        }
        // Other events leave it, and so does a turn's end once a hook gave the effort alone.
        told(&mut usage, "Notification", json!({}));
        assert_eq!(news(&f, &mut usage), None);
        told(
            &mut usage,
            "PreToolUse",
            json!({"effort": {"level": "max"}}),
        );
        told(&mut usage, "UserPromptSubmit", json!({}));
        let max = exact("claude-opus-5", LONG_CONTEXT_LIMIT, Some(Effort::Max));
        assert_eq!(news(&f, &mut usage), max);
        // A hook naming the transcript's model is not ahead of it.
        told(&mut usage, "Stop", runs("claude-haiku-4-5", 200_000, "low"));
        let low = exact("claude-haiku-4-5", 200_000, Some(Effort::Low));
        assert_eq!(news(&f, &mut usage), low);
        append(&f.log, &line(by("claude-sonnet-5", 10)));
        append(&f.log, &said("[Request interrupted by user]"));
        let sonnet = exact("claude-sonnet-5", LONG_CONTEXT_LIMIT, None);
        assert_eq!(news(&f, &mut usage), sonnet);
    }

    #[test]
    fn a_1m_session_is_read_against_1m_from_its_first_message() {
        // The screenshot of 2026-09-26: 52.9k on Opus 5.5 showed "ctx 26%" (of 200k), 5% of 1M.
        let f = fixture();
        append(&f.log, &line(by("claude-opus-5-5", 52_900)));
        let mut usage = Usage::default();
        let message = usage.read("s", std::slice::from_ref(&f.root), &f.log);
        let expected = Control::AgentUsage {
            id: "s".into(),
            context_tokens: 52_900,
            context_limit: LONG_CONTEXT_LIMIT,
            output_tokens: 0,
            model: Some("claude-opus-5-5".into()),
            effort: None,
        };
        assert_eq!(message, Some(expected));
    }

    #[test]
    fn an_interrupt_is_news_only_after_the_first_read_and_while_it_is_last() {
        let f = fixture();
        let esc = said("[Request interrupted by user]");
        // What the transcript held before the first read is old news.
        append(&f.log, &esc);
        let mut usage = Usage::default();
        let read = |usage: &mut Usage| {
            usage.read("s", std::slice::from_ref(&f.root), &f.log);
            usage.interrupted()
        };
        assert!(!read(&mut usage));
        append(&f.log, &said("go on"));
        assert!(!read(&mut usage));
        append(&f.log, &said("[Request interrupted by user for tool use]"));
        assert!(read(&mut usage));
        // Answered once; nothing new is no interrupt.
        assert!(!usage.interrupted());
        assert!(!read(&mut usage));
        // A later message, or a subagent's interrupt, leaves the conversation going on.
        let answer = json!({"type": "assistant", "message": {"stop_reason": "tool_use"}});
        let sub = json!({"type": "user", "isSidechain": true,
                         "message": {"content": "[Request interrupted by user]"}});
        append(&f.log, &format!("{esc}{answer}\n{sub}\n"));
        assert!(!read(&mut usage));
        // The interrupt last, after other records in the same read.
        append(&f.log, &format!("{answer}\n{esc}"));
        assert!(read(&mut usage));
    }
}

//! The resume card (36.12): what happened last in a session, for a user who comes back to it
//! after a while. The user's last prompt and Claude's last answer come from the end of the
//! session's log, read when the card is asked for (never on a hook's path) and never logged; the
//! files of its last turn from Hive's snapshots (27.2). No model is asked anything.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};

use hive_protocol::{Control, TurnFiles};
use serde_json::Value;

use crate::adapter::invisible;
use crate::changes;
use crate::snapshot::Since;

/// How much of the log's end is read: 1 MiB, then, while no prompt is in it (a long turn), 8 and
/// at most 64 MiB.
const WINDOWS: [u64; 3] = [1_048_576, 8_388_608, 67_108_864];
/// The longest line read, 8 MiB: a longer one (a pasted image, a huge tool result) is skipped.
const LINE_LIMIT: u64 = 8_388_608;
/// The most characters kept of a prompt and of an answer; a longer one is cut.
const TEXT_LIMIT: usize = 1000;
/// The most files named.
const FILES_LIMIT: usize = 50;

/// The tags Claude Code writes its own notes to Claude in, as the user's messages: a command and
/// its output, what the editor shows, a reminder, a finished background task, a teammate's word.
/// Any other text that starts with `<` is the user's own ("<div> is not centred").
const OWN_TAGS: [&str; 18] = [
    "command-name",
    "command-message",
    "command-args",
    "command-contents",
    "local-command-stdout",
    "local-command-stderr",
    "local-command-caveat",
    "bash-input",
    "bash-stdout",
    "bash-stderr",
    "system-reminder",
    "ide_opened_file",
    "ide_selection",
    "ide_diagnostics",
    "task-notification",
    "teammate-message",
    "user-prompt-submit-hook",
    "user-memory-input",
];

/// The user's last prompt in a log and Claude's last text after it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Exchange {
    prompt: Option<String>,
    answer: Option<String>,
}

/// The card of the session `id`, whose log is `log` and whose last turn is `since`; what cannot
/// be read is left out.
pub fn card(id: String, log: Option<File>, since: Option<&Since>) -> Control {
    let last = log.and_then(|mut log| last_exchange(&mut log, &WINDOWS).ok());
    let last = last.unwrap_or_default();
    Control::ResumeCard {
        id,
        prompt: last.prompt,
        answer: last.answer,
        files: since.and_then(|since| turn_files(since).ok()),
    }
}

/// The files changed since the turn, by path.
fn turn_files(since: &Since) -> io::Result<TurnFiles> {
    let entries = changes::parse_raw(&since.raw()?);
    let total = entries.len() as u64;
    let shown = entries.iter().take(FILES_LIMIT);
    let paths = shown.map(|(path, ..)| String::from_utf8_lossy(path).into_owned());
    Ok(TurnFiles {
        paths: paths.collect(),
        total,
    })
}

/// The last exchange in `log`, from the first of `windows` (each a length of its end, in bytes)
/// that holds a prompt, else from the last one.
fn last_exchange(log: &mut (impl Read + Seek), windows: &[u64]) -> io::Result<Exchange> {
    let len = log.seek(SeekFrom::End(0))?;
    let mut last = Exchange::default();
    for &window in windows {
        last = exchange_in(log, len, window)?;
        if last.prompt.is_some() || window >= len {
            break;
        }
    }
    Ok(last)
}

/// The last exchange in the last `window` bytes of `log`, which is `len` long. A line cut by
/// the window's start, or still being written, is skipped as any line that is not JSON.
fn exchange_in(log: &mut (impl Read + Seek), len: u64, window: u64) -> io::Result<Exchange> {
    log.seek(SeekFrom::Start(len.saturating_sub(window)))?;
    let mut reader = Reader::default();
    let mut end = BufReader::new(log.take(window));
    each_line(&mut end, LINE_LIMIT, &mut |line| {
        if let Ok(record) = serde_json::from_slice::<Value>(line) {
            reader.record(&record);
        }
    })?;
    Ok(reader.last)
}

/// Gives `take` each line of `log`, without its end; one longer than `limit` bytes is skipped,
/// never held whole.
fn each_line(log: &mut dyn BufRead, limit: u64, take: &mut dyn FnMut(&[u8])) -> io::Result<()> {
    let mut line = Vec::new();
    // One byte more than a line of `limit` bytes: its end, or that it is longer.
    while log.take(limit + 1).read_until(b'\n', &mut line)? > 0 {
        let ended = line.last() == Some(&b'\n');
        let text = &line[..line.len() - usize::from(ended)];
        if text.len() as u64 <= limit {
            take(text);
        } else {
            log.skip_until(b'\n')?;
        }
        line.clear();
    }
    Ok(())
}

/// Reads a log's records in order.
#[derive(Default)]
struct Reader {
    last: Exchange,
    /// A slash command not answered yet: one Claude Code runs by itself ("/clear") is no prompt.
    command: Option<String>,
}

impl Reader {
    /// Takes one record; subagents' and meta messages, a compaction's summary, and what Claude
    /// Code writes in Claude's name (an API error, "No response requested.") are not the
    /// conversation's.
    fn record(&mut self, record: &Value) {
        let flag = |key: &str| record.get(key).and_then(Value::as_bool) == Some(true);
        let skipped = [
            "isSidechain",
            "isMeta",
            "isCompactSummary",
            "isApiErrorMessage",
        ];
        let model = record.pointer("/message/model").and_then(Value::as_str);
        if skipped.into_iter().any(flag) || model == Some("<synthetic>") {
            return;
        }
        let content = record.pointer("/message/content");
        let texts = content.map(texts).unwrap_or_default();
        match record.get("type").and_then(Value::as_str) {
            Some("user") => self.user(&texts),
            Some("assistant") => {
                if let Some(command) = self.command.take() {
                    self.prompt(&command);
                }
                if let Some(text) = texts.last() {
                    self.last.answer = Some(clean(text)).filter(|text| !text.is_empty());
                }
            }
            _ => {}
        }
    }

    fn user(&mut self, texts: &[&str]) {
        // Claude Code writes its own notes to Claude (a command, its output, what the editor
        // shows) as tags, beside what the user wrote.
        let written = texts.iter().find(|text| !own_tag(text));
        if let Some(text) = written {
            if !text.starts_with("[Request interrupted by user") {
                self.prompt(text);
            }
            return;
        }
        for text in texts {
            if let Some(name) = tag(text, "command-name") {
                let args = tag(text, "command-args").unwrap_or_default();
                self.command = Some(format!("{name} {args}"));
            } else if text.starts_with("<local-command-") {
                self.command = None;
            }
        }
    }

    fn prompt(&mut self, text: &str) {
        self.command = None;
        self.last = Exchange {
            prompt: Some(clean(text)).filter(|text| !text.is_empty()),
            answer: None,
        };
    }
}

/// Whether `text` starts with one of [`OWN_TAGS`], with or without attributes.
fn own_tag(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('<') else {
        return false;
    };
    let after = |tag: &&str| rest.strip_prefix(*tag);
    let mut opened = OWN_TAGS.iter().filter_map(after);
    opened.any(|rest| rest.starts_with(['>', ' ']))
}

/// A message's texts, trimmed, without the empty ones.
fn texts(content: &Value) -> Vec<&str> {
    let texts: Vec<&str> = match content {
        Value::String(text) => vec![text],
        Value::Array(blocks) => {
            let text = |b: &Value| b.get("type").and_then(Value::as_str) == Some("text");
            let blocks = blocks.iter().filter(|b| text(b));
            blocks.filter_map(|b| b.get("text")?.as_str()).collect()
        }
        _ => Vec::new(),
    };
    let trimmed = texts.into_iter().map(str::trim);
    trimmed.filter(|text| !text.is_empty()).collect()
}

/// What the tag `name` holds in `text`.
fn tag<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(&format!("<{name}>"))?;
    let (inside, _) = rest.split_once(&format!("</{name}>"))?;
    Some(inside.trim())
}

/// `text` fit to show: its lines kept, other control and invisible characters dropped (a tab as
/// a space), trimmed and cut at [`TEXT_LIMIT`] characters (then ending with "…").
fn clean(text: &str) -> String {
    let shown = text.chars().map(|c| if c == '\t' { ' ' } else { c });
    let shown: String = shown.filter(|&c| c == '\n' || !invisible(c)).collect();
    let mut chars = shown.trim().chars();
    let mut out: String = chars.by_ref().take(TEXT_LIMIT).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use serde_json::json;

    use super::*;
    use crate::snapshot::Snapshots;

    fn user(content: Value) -> Value {
        json!({ "type": "user", "message": { "role": "user", "content": content } })
    }

    fn assistant(text: &str) -> Value {
        let content = json!([{ "type": "text", "text": text }]);
        json!({ "type": "assistant", "message": { "role": "assistant", "content": content } })
    }

    /// A message Claude Code writes as Claude's.
    fn synthetic(text: &str) -> Value {
        let mut record = assistant(text);
        record["message"]["model"] = json!("<synthetic>");
        record
    }

    fn flagged(mut record: Value, flag: &str) -> Value {
        record[flag] = json!(true);
        record
    }

    fn log(records: &[Value]) -> Vec<u8> {
        let lines: Vec<String> = records.iter().map(|r| format!("{r}\n")).collect();
        lines.concat().into_bytes()
    }

    fn read(records: &[Value]) -> (Option<String>, Option<String>) {
        let last = last_exchange(&mut Cursor::new(log(records)), &WINDOWS).unwrap();
        (last.prompt, last.answer)
    }

    fn some(prompt: &str, answer: &str) -> (Option<String>, Option<String>) {
        (Some(prompt.to_owned()), Some(answer.to_owned()))
    }

    #[test]
    fn the_last_prompt_and_the_last_text_after_it() {
        let tool = json!([{ "type": "tool_use", "id": "t", "name": "Bash", "input": {} }]);
        let result = json!([{ "type": "tool_result", "tool_use_id": "t", "content": "out" }]);
        let mut call = assistant("");
        call["message"]["content"] = tool;
        let two = json!([
            { "type": "text", "text": "<ide_opened_file>a.rs</ide_opened_file>" },
            { "type": "image", "text": "no" },
            { "type": "text", "text": "  fix the login\nand test it " },
        ]);
        let mut records = vec![
            user(json!("first")),
            assistant("one"),
            user(two),
            assistant("Looking."),
            call,
            user(result),
        ];
        assert_eq!(
            read(&records),
            some("fix the login\nand test it", "Looking.")
        );
        records.push(assistant("Done."));
        records.push(json!({ "type": "system", "message": { "content": "no" } }));
        assert_eq!(read(&records), some("fix the login\nand test it", "Done."));
        // A new prompt has no answer yet.
        records.push(user(json!("now the logout")));
        assert_eq!(read(&records), (Some("now the logout".into()), None));
        assert_eq!(read(&[]), (None, None));
    }

    #[test]
    fn what_is_not_the_users_or_claudes_is_skipped() {
        let base = [user(json!("fix it")), assistant("Done.")];
        for other in [
            flagged(user(json!("a subagent's")), "isSidechain"),
            flagged(assistant("a subagent's"), "isSidechain"),
            flagged(user(json!("a caveat")), "isMeta"),
            flagged(user(json!("a summary")), "isCompactSummary"),
            user(json!("[Request interrupted by user]")),
            user(json!([{ "type": "text", "text": "[Request interrupted by user for tool use]" }])),
            user(json!("<task-notification>done</task-notification>")),
            user(json!("<system-reminder>\nnote\n</system-reminder>")),
            user(json!("<ide_opened_file>a.rs</ide_opened_file>")),
            user(json!(
                "<bash-stdout>ok</bash-stdout><bash-stderr></bash-stderr>"
            )),
            synthetic("No response requested."),
            flagged(assistant("API Error: 529"), "isApiErrorMessage"),
            user(json!(" \n ")),
            user(json!(7)),
            json!({ "type": "user" }),
            json!({ "type": "summary", "message": { "content": "no" } }),
            json!(["user"]),
        ] {
            let records = [&base[..], std::slice::from_ref(&other)].concat();
            assert_eq!(read(&records), some("fix it", "Done."), "{other}");
        }
    }

    /// Only Claude Code's own tags are its notes: a user may write any other.
    #[test]
    fn a_prompt_that_starts_with_a_tag_of_the_users_is_a_prompt() {
        for prompt in [
            "<div> is not centred",
            "<T> does not infer here",
            "< 5 items breaks it",
            "<ide> is a typo",
            "<bash-inputs> too",
            "<command-name",
        ] {
            let records = [user(json!("before")), user(json!(prompt)), assistant("ok")];
            assert_eq!(read(&records), some(prompt, "ok"));
        }
        // A tag with attributes is still its own.
        let own = user(json!(
            "<teammate-message teammate_id=\"a\">hi</teammate-message>"
        ));
        let records = [user(json!("fix it")), own, assistant("ok")];
        assert_eq!(read(&records), some("fix it", "ok"));
    }

    #[test]
    fn a_slash_command_is_a_prompt_once_claude_answers_it() {
        let command = |name: &str, args: &str| {
            user(json!(format!(
                "<command-message>x</command-message>\n<command-name>{name}</command-name>\n<command-args>{args}</command-args>"
            )))
        };
        let before = [user(json!("fix it")), assistant("Done.")];
        let output = user(json!("<local-command-stdout>ok</local-command-stdout>"));
        // One Claude Code ran by itself: no prompt, answered or not.
        let mut records = before.to_vec();
        records.extend([command("/model", "opus"), output]);
        assert_eq!(read(&records), some("fix it", "Done."));
        records.push(assistant("Still here."));
        assert_eq!(read(&records), some("fix it", "Still here."));
        // One Claude answers, with its arguments.
        let mut records = before.to_vec();
        records.extend([
            command("/stage", "36"),
            flagged(user(json!("the skill")), "isMeta"),
        ]);
        assert_eq!(read(&records), some("fix it", "Done."));
        records.push(assistant("On it."));
        assert_eq!(read(&records), some("/stage 36", "On it."));
        // What Claude Code writes in Claude's name answers nothing.
        let mut local = before.to_vec();
        local.extend([command("/compact", ""), synthetic("No response requested.")]);
        assert_eq!(read(&local), some("fix it", "Done."));
        // Its answer goes on being its own.
        records.push(assistant("Finished."));
        assert_eq!(read(&records), some("/stage 36", "Finished."));
        // One never answered is not the next answer's.
        let mut records = before.to_vec();
        records.extend([command("/stage", ""), user(json!("go")), assistant("Went.")]);
        assert_eq!(read(&records), some("go", "Went."));
        // Without arguments, or with its tag unclosed.
        assert_eq!(
            read(&[command("/stage", ""), assistant("On it.")]),
            some("/stage", "On it.")
        );
        let open = user(json!("<command-name>/stage"));
        assert_eq!(read(&[open, assistant("a")]), (None, Some("a".into())));
    }

    #[test]
    fn texts_are_cleaned_and_cut() {
        let dirty = "a\tb\r\nc\u{1b}[31m\u{202E}\u{200B}";
        assert_eq!(
            read(&[user(json!(dirty)), assistant(dirty)]),
            some("a b\nc[31m", "a b\nc[31m")
        );
        let most = "é".repeat(TEXT_LIMIT);
        let long = format!("{most}é");
        assert_eq!(
            read(&[user(json!(most)), assistant(&long)]),
            some(&most, &format!("{most}…"))
        );
    }

    #[test]
    fn only_the_end_of_a_long_log_is_read() {
        let old = log(&[user(json!("old")), assistant("before")]);
        let new = log(&[user(json!("new")), assistant("after")]);
        let all = [old.clone(), new.clone()].concat();
        let read = |windows: &[u64]| {
            let last = last_exchange(&mut Cursor::new(&all), windows).unwrap();
            (last.prompt, last.answer)
        };
        let end = new.len() as u64;
        // The first line, cut, is skipped; the whole of it counts.
        assert_eq!(read(&[end]), some("new", "after"));
        assert_eq!(read(&[end - 1]), (None, Some("after".into())));
        // A window with no prompt: the next one.
        assert_eq!(read(&[end - 1, end + 3]), some("new", "after"));
        assert_eq!(read(&[end, 0]), some("new", "after"));
        assert_eq!(read(&[all.len() as u64, 0]), some("new", "after"));
        // The first holds the whole log: nothing more to read.
        let none = log(&[assistant("only")]);
        let last = last_exchange(&mut Cursor::new(&none), &[none.len() as u64, 0]).unwrap();
        assert_eq!(last.answer.as_deref(), Some("only"));
    }

    #[test]
    fn a_malformed_log_still_gives_what_it_can() {
        let mut bytes = b"\xff\xfe not json\n{\"type\":\n\n".to_vec();
        bytes.extend(log(&[user(json!("fix it")), assistant("Done.")]));
        bytes.extend(br#"{"type":"assistant","message":{"content":"half"#);
        let last = last_exchange(&mut Cursor::new(bytes), &WINDOWS).unwrap();
        assert_eq!((last.prompt, last.answer), some("fix it", "Done."));
    }

    /// A line too long to be a prompt or an answer (a pasted image, a huge tool result) is
    /// skipped without being held; the lines around it are read.
    #[test]
    fn a_line_over_the_limit_is_skipped() {
        let records = [user(json!("fix it")), assistant("Done.")];
        let exact = log(&records[..1]).len() as u64 - 1;
        let read = |bytes: &[u8], limit: u64| {
            let mut reader = Reader::default();
            each_line(&mut Cursor::new(bytes), limit, &mut |line| {
                if let Ok(record) = serde_json::from_slice(line) {
                    reader.record(&record);
                }
            })
            .unwrap();
            (reader.last.prompt, reader.last.answer)
        };
        let long = format!("{}\n", "x".repeat(LINE_LIMIT as usize + 1));
        let all = [&log(&records[..1]), long.as_bytes(), &log(&records[1..])].concat();
        assert_eq!(read(&all, LINE_LIMIT), some("fix it", "Done."));
        // As long as the limit is read, one more byte is not; the last line needs no end.
        let line = log(&records[..1]);
        let line = &line[..line.len() - 1];
        assert_eq!(read(line, exact), (Some("fix it".into()), None));
        assert_eq!(read(line, exact - 1), (None, None));
        let ended = log(&records[..1]);
        assert_eq!(read(&ended, exact), (Some("fix it".into()), None));
        assert_eq!(read(&ended, exact - 1), (None, None));
        let mut lines = Vec::new();
        let mut keep = |line: &[u8]| lines.push(line.to_vec());
        each_line(&mut Cursor::new(b"a\n\nbcd\nef"), 2, &mut keep).unwrap();
        assert_eq!(lines, [b"a".to_vec(), b"".to_vec(), b"ef".to_vec()]);
    }

    /// Wherever the window starts, a log cut there is read to its end.
    #[test]
    fn a_log_cut_anywhere_is_read() {
        let bytes = log(&[user(json!("fíx it")), assistant("Dône.")]);
        for window in 0..=bytes.len() as u64 {
            let last = last_exchange(&mut Cursor::new(&bytes), &[window]).unwrap();
            let whole = window == bytes.len() as u64;
            assert_eq!(last.prompt.is_some(), whole, "{window}");
        }
    }

    #[test]
    fn a_text_with_nothing_to_show_is_left_out() {
        let blank = "\u{200B}\u{202E}";
        assert_eq!(read(&[user(json!(blank)), assistant(blank)]), (None, None));
    }

    #[test]
    fn a_card_names_what_the_turn_changed_and_leaves_out_what_cannot_be_read() {
        use crate::health::tests::{commit, run};
        let tmp = tempfile::tempdir().unwrap();
        let top = crate::paths::canonical(tmp.path()).unwrap();
        let file = top.join("s.jsonl");
        std::fs::write(&file, log(&[user(json!("p")), assistant("a")])).unwrap();
        let made = card("s".into(), File::open(&file).ok(), None);
        let read = |files| Control::ResumeCard {
            id: "s".into(),
            prompt: Some("p".into()),
            answer: Some("a".into()),
            files,
        };
        assert_eq!(made, read(None));

        let root = top.join("r");
        std::fs::create_dir(&root).unwrap();
        run(&root, &["init", "-q", "-b", "main"]);
        commit(&root, "a");
        let snapshots = Snapshots::new(top.join("snapshots"));
        let id = root.display().to_string();
        snapshots.take(&root, &id, "s", 1).unwrap();
        let since = snapshots.since(&root, &id, "s").unwrap();
        let of = || card("s".into(), File::open(&file).ok(), Some(&since));
        let files = |paths: Vec<String>, total| Some(TurnFiles { paths, total });
        assert_eq!(of(), read(files(vec![], 0)));
        for i in 0..=FILES_LIMIT {
            std::fs::write(root.join(format!("f{i:02}")), "x\n").unwrap();
        }
        let named = (0..FILES_LIMIT).map(|i| format!("f{i:02}")).collect();
        assert_eq!(of(), read(files(named, FILES_LIMIT as u64 + 1)));
        // The worktree gone meanwhile: nothing to compare. And a folder is no log.
        std::fs::remove_dir_all(&root).unwrap();
        let none = Control::ResumeCard {
            id: "s".into(),
            prompt: None,
            answer: None,
            files: None,
        };
        assert_eq!(card("s".into(), None, Some(&since)), none);
        assert_eq!(card("s".into(), File::open(&top).ok(), None), none);
    }
}

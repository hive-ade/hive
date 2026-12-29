//! An open file's diagnostics (30.4b, spike §7): pushed by its server
//! (`textDocument/publishDiagnostics`, pyright) or pulled from one whose capabilities have
//! `diagnosticProvider` (`textDocument/diagnostic`, TypeScript 7), turned into the app's UTF-16
//! offsets in the text they are about, capped, and sent to each session that has the file open
//! with its own `seq` (`code_diagnostics`).

use std::path::PathBuf;

use hive_protocol::{
    CODE_DIAGNOSTIC_CODE, CODE_DIAGNOSTIC_TEXT, CODE_DIAGNOSTICS, CodeChange, CodeDiagnostic,
    CodeSeverity, Control,
};
use serde_json::{Map, Value};

use super::text::{self, Position};
use super::{Doc, Key, Manager, State, capped, current, lsp, provides, up};

/// An open file: its worktree and path.
type Id = (String, String);

/// `text` cut at `most` characters, without control characters but line breaks and tabs (a
/// server's message is often several lines).
fn clip(text: &str, most: usize) -> String {
    let kept = |c: &char| !c.is_control() || matches!(c, '\n' | '\t');
    text.chars().filter(kept).take(most).collect()
}

/// A position of a server's, untrusted: anything but a number is 0.
fn position(value: &Value) -> Position {
    let number = |key: &str| u32::try_from(value[key].as_u64().unwrap_or(0)).unwrap_or(u32::MAX);
    Position {
        line: number("line"),
        character: number("character"),
    }
}

/// The offsets of `ends` in `doc`, the lines counted once: one past its line is the line's end
/// (before its break, as LSP has clients take it), one past the text the text's end, since a
/// server's positions are untrusted. Each end is asked with the start of the line after it,
/// one before which its line ends.
fn clamped(doc: &text::Doc, ends: &[Position]) -> Vec<u32> {
    let asked: Vec<Position> = (ends.iter())
        .flat_map(|&p| {
            [
                p,
                Position {
                    line: p.line.saturating_add(1),
                    character: 0,
                },
            ]
        })
        .collect();
    let end = doc.units();
    (doc.offsets(&asked).chunks(2))
        .map(|found| match found {
            [Some(at), _] => *at,
            [None, Some(next)] => next - 1,
            _ => end,
        })
        .map(|at| u32::try_from(at).unwrap_or(u32::MAX))
        .collect()
}

/// The server's `diagnostics` (LSP's list) about `doc`: at most [`CODE_DIAGNOSTICS`], their
/// ranges as offsets in it (`to` never before `from`), their texts clipped.
pub fn items(doc: &text::Doc, diagnostics: Value) -> Vec<CodeDiagnostic> {
    let (list, _) = capped(diagnostics, CODE_DIAGNOSTICS);
    let ends: Vec<Position> = (list.iter())
        .flat_map(|d| [&d["range"]["start"], &d["range"]["end"]].map(position))
        .collect();
    let offsets = clamped(doc, &ends);
    (list.iter().zip(offsets.chunks(2)))
        .map(|(d, at)| CodeDiagnostic {
            from: at[0],
            to: at[1].max(at[0]),
            severity: match d["severity"].as_u64() {
                Some(2) => CodeSeverity::Warning,
                Some(3) => CodeSeverity::Info,
                Some(4) => CodeSeverity::Hint,
                // LSP leaves a missing one to the client: an error.
                _ => CodeSeverity::Error,
            },
            message: clip(
                d["message"].as_str().unwrap_or_default(),
                CODE_DIAGNOSTIC_TEXT,
            ),
            code: match &d["code"] {
                Value::String(code) => Some(clip(code, CODE_DIAGNOSTIC_CODE)),
                Value::Number(code) => Some(code.to_string()),
                _ => None,
            },
        })
        .collect()
}

/// The field `key` of a server's `value`, taken out (`value[key]` would panic on a value that
/// is not an object).
fn take(value: &mut Value, key: &str) -> Value {
    value.get_mut(key).map(Value::take).unwrap_or_default()
}

/// `doc`'s diagnostics moved through `changes` (applied in order, each on the text the one
/// before left), so those of one source still match the text when the other's come first (a
/// push after an edit, the pull still about to go).
pub(super) fn follow(doc: &mut Doc, changes: &[CodeChange]) {
    for change in changes {
        let (from, to) = (change.from, change.to);
        let added = u32::try_from(change.text.encode_utf16().count()).unwrap_or(u32::MAX);
        let moved = |at: u32| match at {
            at if at <= from => at,
            at if at >= to => (at - (to - from)).saturating_add(added),
            _ => from,
        };
        for d in doc.pushed.iter_mut().chain(doc.pulled.iter_mut()) {
            d.from = moved(d.from);
            d.to = moved(d.to).max(d.from);
        }
    }
}

/// Whether `key`'s server is Hive's own copy.
pub(super) fn copied(state: &State, key: &Key) -> bool {
    (state.servers.get(key)).is_some_and(|server| server.stored.is_some())
}

/// The file's URI, as the service writes it.
fn uri((worktree, path): &Id) -> String {
    lsp::uri(&PathBuf::from(worktree).join(path).to_string_lossy())
}

/// `uri` with every `%XX` decoded: servers escape different characters (rust-analyzer leaves
/// `@+()!$&'*,;=:`, vscode-uri `!'()*`), so URIs are compared decoded.
pub(super) fn decoded(uri: &str) -> Vec<u8> {
    let bytes = uri.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    // The digits of a `%XX` decoded, passed over (a loop bounded by the URI's bytes).
    let mut skip = 0;
    for (i, &byte) in bytes.iter().enumerate() {
        if skip > 0 {
            skip -= 1;
            continue;
        }
        // Two hex digits only: `from_str_radix` would take `+F` as a number.
        let hex = (bytes.get(i + 1..i + 3))
            .filter(|h| h.iter().all(u8::is_ascii_hexdigit))
            .and_then(|h| std::str::from_utf8(h).ok());
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(decoded) if byte == b'%' => {
                out.push(decoded);
                skip = 2;
            }
            _ => out.push(byte),
        }
    }
    out
}

impl Manager {
    /// Whether `language`'s diagnostics are shown (`code.diagnostics_off`).
    pub(super) fn diagnosing(state: &State, language: &str) -> bool {
        !(state.settings.code.diagnostics_off.iter()).any(|off| off == language)
    }

    /// The open file `id`'s (`doc`'s) diagnostics, the pushed and the pulled (rust-analyzer
    /// pulls its own and pushes `cargo check`'s), at most [`CODE_DIAGNOSTICS`], sent to each
    /// session that has it open, at its `seq`; none of them, but why, when Hive's own `copy`
    /// serves it and its project's TypeScript is older (38.21c), and nothing until that is known.
    pub(super) fn send_diagnostics(&self, id: &Id, doc: &mut Doc, copy: bool) {
        if copy && !doc.read {
            doc.held = true;
            return;
        }
        let hidden = doc.hidden.clone().filter(|_| copy);
        let most = if hidden.is_some() {
            0
        } else {
            CODE_DIAGNOSTICS
        };
        let both = doc.pushed.iter().chain(&doc.pulled);
        let items: Vec<CodeDiagnostic> = both.take(most).cloned().collect();
        doc.diagnosed = !items.is_empty() || hidden.is_some();
        for (&session, &seq) in &doc.sessions {
            let message = Control::CodeDiagnostics {
                worktree: id.0.clone(),
                path: id.1.clone(),
                seq,
                items: items.clone(),
                hidden: hidden.clone(),
            };
            let _ = self.inner.out.send((Some(session), message));
        }
    }

    /// The open file `id`'s (`doc`'s) diagnostics are forgotten, and taken away from its
    /// sessions when they had any.
    pub(super) fn unshow(&self, id: &Id, doc: &mut Doc) {
        doc.pushed.clear();
        doc.pulled.clear();
        doc.held = false;
        if doc.diagnosed {
            self.send_diagnostics(id, doc, false);
        }
    }

    /// The diagnostics shown, or held, for `key`'s open files (of its language when `only_off`, those
    /// turned off) are taken away: its server stopped, or they were turned off.
    pub(super) fn clear_diagnostics(&self, state: &mut State, key: &Key, only_off: bool) {
        let off = !Self::diagnosing(state, &key.1);
        let shown = (state.docs.iter_mut())
            .filter(|((w, _), d)| *w == key.0 && d.language == key.1 && (d.diagnosed || d.held));
        for (id, doc) in shown.filter(|_| !only_off || off) {
            self.unshow(id, doc);
        }
    }

    /// `textDocument/publishDiagnostics` of `key`'s server, still its `generation`: for a file
    /// open at it, at the text it has (its `version`, when the server says), with the
    /// language's diagnostics on.
    pub(super) fn pushed(&self, state: &mut State, (key, generation): (&Key, u64), params: Value) {
        let mut params = params;
        let up = current(state, key, generation).is_some();
        let diagnosing = Self::diagnosing(state, &key.1);
        let copy = copied(state, key);
        let wanted = decoded(params["uri"].as_str().unwrap_or_default());
        let version = params["version"].as_i64();
        let open = (state.docs.iter_mut()).find(|(id, d)| {
            up && id.0 == key.0 && d.language == key.1 && d.synced && decoded(&uri(id)) == wanted
        });
        let Some((id, doc)) = open else {
            return;
        };
        let fresh = version.is_none_or(|v| v == doc.version);
        let (Some(text), true) = (&doc.text, fresh && diagnosing) else {
            return;
        };
        doc.pushed = items(text, take(&mut params, "diagnostics"));
        self.send_diagnostics(id, doc, copy);
    }

    /// The open file `id` changed at its server (opened, edited): its diagnostics are pulled
    /// after [`super::Config::pull_after`], unless it changes again first, from a server that
    /// serves them.
    pub(super) fn pull_later(&self, state: &mut State, id: &Id, capabilities: &Value) {
        // Its callers found it open.
        let doc = state
            .docs
            .get_mut(id)
            .filter(|_| provides(capabilities, "diagnosticProvider"));
        let Some(doc) = doc else {
            return;
        };
        doc.pull += 1;
        let (manager, id, pull) = (self.clone(), id.clone(), doc.pull);
        let wait = self.inner.config.pull_after;
        tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            manager.pull(&id, pull).await;
        });
    }

    /// `key`'s open files, at its server, have their diagnostics pulled (its indexing ended, or
    /// they were turned on again), when it serves them.
    pub(super) fn repull(&self, state: &mut State, key: &Key) {
        let capabilities = up(state, key).map(|(running, _)| running.capabilities());
        let ids: Vec<Id> = (state.docs.iter())
            .filter(|((w, _), d)| *w == key.0 && d.language == key.1 && d.synced)
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            self.pull_later(state, &id, capabilities.as_ref().unwrap_or(&Value::Null));
        }
    }

    /// Pulls the open file `id`'s diagnostics, unless it changed since its `pull`-th change;
    /// the answer is dropped when the text moved on meanwhile (the next pull is about that).
    pub(super) async fn pull(&self, id: &Id, pull: u64) {
        let asked = {
            let state = self.state();
            let doc = state.docs.get(id).filter(|d| d.pull == pull);
            let doc = doc.filter(|d| Self::diagnosing(&state, &d.language));
            doc.and_then(|d| Some((d.sessions.first_key_value()?, d.version)))
                .map(|((&session, &seq), version)| (session, seq, version))
        };
        let Some((session, seq, version)) = asked else {
            return;
        };
        let method = "textDocument/diagnostic";
        let place = (id.0.as_str(), id.1.as_str());
        // Hive's own question, which keeps its server no longer than the user's use of it does.
        let asked = (Map::new(), true, false);
        let answer = self.ask((session, seq), place, method, asked, None);
        let Ok(mut answer) = answer.await else {
            return;
        };
        let mut state = self.state();
        // `unchanged` (a result id the service never sends) or anything else: nothing new.
        let full = answer["kind"] == "full";
        // Turned off meanwhile: nothing.
        let on = (state.docs.get(id)).is_some_and(|d| Self::diagnosing(&state, &d.language));
        let language = state.docs.get(id).map(|d| d.language.clone());
        let copy = language.is_some_and(|language| copied(&state, &(id.0.clone(), language)));
        let fresh = |d: &&mut Doc| full && on && d.version == version && d.synced;
        if let Some(doc) = state.docs.get_mut(id).filter(fresh) {
            let list = take(&mut answer, "items");
            doc.pulled = (doc.text.as_ref()).map_or_else(Vec::new, |text| items(text, list));
            self.send_diagnostics(id, doc, copy);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn diagnostic(range: [(u64, u64); 2], rest: Value) -> Value {
        let mut d = json!({"range": {
            "start": {"line": range[0].0, "character": range[0].1},
            "end": {"line": range[1].0, "character": range[1].1},
        }});
        d.as_object_mut()
            .unwrap()
            .extend(rest.as_object().unwrap().clone());
        d
    }

    #[test]
    fn a_servers_diagnostics_become_offsets_severities_and_clipped_texts() {
        let doc = text::Doc::new("let x = 1;\nlet y😀 = x;\n");
        let list = json!([
            diagnostic(
                [(0, 4), (0, 5)],
                json!({"severity": 1, "message": "a", "code": "E1"})
            ),
            diagnostic(
                [(1, 4), (1, 7)],
                json!({"severity": 2, "message": "b", "code": 7})
            ),
            diagnostic(
                [(1, 0), (5, 0)],
                json!({"severity": 3, "message": "c\n\td\u{7}"})
            ),
            // Ends before it starts: empty, at its start.
            diagnostic([(1, 2), (0, 0)], json!({"severity": 4})),
            // No severity is an error; anything else in place of a number is 0.
            json!({"range": {"start": {"line": "x"}}, "message": 3, "code": [1]}),
            // Past its line: the line's end, before its break.
            diagnostic([(0, 99), (1, 99)], json!({"severity": 1})),
        ]);
        let got = items(&doc, list);
        let item = |from, to, severity, message: &str, code: Option<&str>| CodeDiagnostic {
            from,
            to,
            severity,
            message: message.into(),
            code: code.map(str::to_owned),
        };
        let expected = [
            item(4, 5, CodeSeverity::Error, "a", Some("E1")),
            item(15, 18, CodeSeverity::Warning, "b", Some("7")),
            item(11, 24, CodeSeverity::Info, "c\n\td", None),
            item(13, 13, CodeSeverity::Hint, "", None),
            item(0, 0, CodeSeverity::Error, "", None),
            item(10, 23, CodeSeverity::Error, "", None),
        ];
        assert_eq!(got, expected);
        assert_eq!(items(&doc, json!({"not": "a list"})), []);
    }

    #[test]
    fn five_hundred_diagnostics_cost_far_less_than_a_count_of_the_text_each() {
        // On a text of 1 MiB, against one count of the text, timed alike (best of three,
        // interleaved), so a loaded machine slows both: a count per end would take some 1,000.
        let doc = text::Doc::new(&"x\n".repeat(hive_protocol::CODE_TEXT_LIMIT / 2));
        let list: Vec<Value> = (0..500)
            .map(|i| diagnostic([(i * 1000, 0), (i * 1000, 1)], json!({})))
            .collect();
        let fastest = |times: &[std::time::Duration]| times.iter().min().copied().unwrap();
        let (mut count, mut converted) = (Vec::new(), Vec::new());
        for _ in 0..3 {
            let start = std::time::Instant::now();
            assert_eq!(doc.position(doc.units()).line, 524_288);
            count.push(start.elapsed());
            let asked = Value::Array(list.clone());
            let start = std::time::Instant::now();
            let got = items(&doc, asked);
            converted.push(start.elapsed());
            assert_eq!((got[499].from, got[499].to), (998_000, 998_001));
        }
        let (count, converted) = (fastest(&count), fastest(&converted));
        assert!(
            converted < count * 50,
            "{converted:?} against {count:?} for a count"
        );
    }

    #[test]
    fn at_most_500_diagnostics_are_kept_their_texts_clipped() {
        let doc = text::Doc::new("x");
        let long = json!({"message": "é".repeat(5000), "code": "c".repeat(500)});
        let list = Value::Array(vec![diagnostic([(0, 0), (0, 1)], long); 600]);
        let got = items(&doc, list);
        assert_eq!(got.len(), CODE_DIAGNOSTICS);
        assert_eq!(got[0].message.chars().count(), CODE_DIAGNOSTIC_TEXT);
        assert_eq!(
            got[0].code.as_deref().map(str::len),
            Some(CODE_DIAGNOSTIC_CODE)
        );
        // The most a message can hold fits in one frame, every character as JSON's longest.
        let worst = CodeDiagnostic {
            from: u32::MAX,
            to: u32::MAX,
            severity: CodeSeverity::Warning,
            message: "\u{1}".repeat(CODE_DIAGNOSTIC_TEXT),
            code: Some("\u{1}".repeat(CODE_DIAGNOSTIC_CODE)),
        };
        let message = Control::CodeDiagnostics {
            worktree: "w".repeat(4096),
            path: "p".repeat(4096),
            seq: u64::MAX,
            items: vec![worst; CODE_DIAGNOSTICS],
            hidden: None,
        };
        let size = serde_json::to_vec(&message).unwrap().len();
        assert!(size < hive_protocol::MAX_PAYLOAD, "{size}");
    }
}

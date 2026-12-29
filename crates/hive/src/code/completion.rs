//! Completion while typing (31.5, spike §7): `complete` asks the file's server for
//! `textDocument/completion` at the editor's cursor, only when it says `completionProvider`,
//! and only after a word or one of the server's trigger characters (or when the keymap's
//! "complete" asked); `resolve_completion` asks `completionItem/resolve` for the item the
//! popup selected, for its docs and its further edits (an import).
//!
//! A server's answer is untrusted, and may list thousands of items whatever was typed: the
//! items the typed word matches (its characters in order, any case) are kept, in the server's
//! order (`sortText`), at most [`COMPLETION_ITEMS`] and [`BUDGET`] bytes as JSON. Each label
//! and detail is clipped; an item's text is its `textEdit`'s, else its `insertText` or label
//! over the typed word, a snippet made plain text ([`plain`]: each placeholder its default
//! text, no tab stops); an item whose text is past [`COMPLETION_TEXT`] or whose range is not
//! one of the text around the cursor is left out. Every place is turned into offsets of the
//! text still at `seq`: one that moved on meanwhile is not answered.

use hive_protocol::{
    COMPLETION_DETAIL, COMPLETION_DOC_LIMIT, COMPLETION_EDITS, COMPLETION_ITEMS, COMPLETION_LABEL,
    COMPLETION_TEXT, CodeChange, CompletionItem, Control,
};
use serde_json::{Value, json};

use super::hover::{fenced, markdown, plain as plain_markdown};
use super::occurrences::position;
use super::snippet::plain;
use super::text::Position;
use super::{Manager, QueryError, provides};

/// The request asked of the server.
pub const METHOD: &str = "textDocument/completion";
/// The request asked for an item's docs.
pub const RESOLVE: &str = "completionItem/resolve";
/// The most bytes of a `completions`' items as JSON, well inside a frame (`MAX_PAYLOAD`).
pub const BUDGET: usize = 1 << 20;

/// A session's last completion: what it answered, its items as the server gave them.
pub struct Kept {
    pub(super) id: u64,
    pub(super) worktree: String,
    pub(super) path: String,
    pub(super) items: Vec<Value>,
}

/// Whether the UTF-16 unit `unit` is part of a word: a letter, a digit, `_` or `$` (any
/// character outside the Basic Multilingual Plane counts as a letter).
fn word_unit(unit: u16) -> bool {
    if (0xD800..=0xDFFF).contains(&unit) {
        return true;
    }
    char::from_u32(u32::from(unit)).is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '$')
}

/// Where the word that ends `before` starts.
fn word_start(before: &[u16]) -> usize {
    let typed = before.iter().rev().take_while(|&&u| word_unit(u)).count();
    before.len() - typed
}

/// Whether `word`'s characters are in `label` in order, any case (as the popup matches them,
/// more loosely).
fn matches(word: &str, label: &str) -> bool {
    let mut label = label.chars().flat_map(char::to_lowercase);
    word.chars()
        .flat_map(char::to_lowercase)
        .all(|c| label.any(|l| l == c))
}

/// An LSP `Range`'s two ends.
fn range(value: &Value) -> Option<(Position, Position)> {
    Some((position(&value["start"])?, position(&value["end"])?))
}

/// What an item does to the text before its places are counted: its label and detail as the
/// popup shows them, its text, its range (none: the typed word), and its further edits (none
/// when any of them is past a limit).
struct Found {
    raw: Value,
    label: String,
    detail: Option<String>,
    text: String,
    range: Option<(Position, Position)>,
    edits: Vec<(Position, Position, String)>,
}

/// The further edits `value` (`additionalTextEdits`) of an item: none when they are more than
/// [`COMPLETION_EDITS`], or any is not an edit or has a text past [`COMPLETION_TEXT`].
fn further(value: &Value) -> Vec<(Position, Position, String)> {
    let list = value.as_array().map_or(&[][..], Vec::as_slice);
    if list.len() > COMPLETION_EDITS {
        return Vec::new();
    }
    let edit = |edit: &Value| {
        let (start, end) = range(&edit["range"])?;
        let text = edit["newText"].as_str()?;
        (text.len() <= COMPLETION_TEXT).then(|| (start, end, text.to_owned()))
    };
    list.iter()
        .map(edit)
        .collect::<Option<_>>()
        .unwrap_or_default()
}

/// The item `raw` of a list whose `itemDefaults` are `defaults`, before its places are
/// counted; `None` when it is not one the popup can show or apply.
fn found(raw: Value, defaults: &Value) -> Option<Found> {
    let label = crate::adapter::clip(raw["label"].as_str()?, COMPLETION_LABEL);
    if label.is_empty() {
        return None;
    }
    let details = &raw["labelDetails"];
    let detail = (raw["detail"].as_str())
        .or_else(|| details["description"].as_str())
        .or_else(|| details["detail"].as_str())
        .map(|detail| crate::adapter::clip(detail, COMPLETION_DETAIL))
        .filter(|detail| !detail.is_empty());
    let edit = &raw["textEdit"];
    let (text, range) = if edit.is_object() {
        // A `TextEdit`, or an `InsertReplaceEdit` (its insert range, as VS Code's default).
        let place = edit.get("range").unwrap_or(&edit["insert"]);
        (edit["newText"].as_str()?, Some(range(place)?))
    } else {
        let default = &defaults["editRange"];
        let text = (raw["textEditText"].as_str().filter(|_| !default.is_null()))
            .or_else(|| raw["insertText"].as_str())
            .unwrap_or(raw["label"].as_str()?);
        let place = default.get("insert").unwrap_or(default);
        let range = if default.is_null() {
            None
        } else {
            Some(range(place)?)
        };
        (text, range)
    };
    // Measured before it is read as a snippet, which only shortens it.
    if text.len() > COMPLETION_TEXT {
        return None;
    }
    let format = raw["insertTextFormat"].as_u64();
    let snippet = format.or_else(|| defaults["insertTextFormat"].as_u64()) == Some(2);
    let text = if snippet {
        plain(text)
    } else {
        text.to_owned()
    };
    let edits = further(&raw["additionalTextEdits"]);
    Some(Found {
        raw,
        label,
        detail,
        text,
        range,
        edits,
    })
}

/// The server's completion answer: its items, its `itemDefaults` and whether it is
/// incomplete. Anything but a list or a `CompletionList` is no items.
fn listed(answer: Value) -> (Vec<Value>, Value, bool) {
    match answer {
        Value::Array(items) => (items, Value::Null, false),
        Value::Object(mut list) => {
            let items = match list.remove("items") {
                Some(Value::Array(items)) => items,
                _ => Vec::new(),
            };
            let incomplete = list.get("isIncomplete") == Some(&Value::Bool(true));
            let defaults = list.remove("itemDefaults").unwrap_or(Value::Null);
            (items, defaults, incomplete)
        }
        _ => (Vec::new(), Value::Null, false),
    }
}

/// The items `word` matches, in the server's order (its `sortText`, else its label).
fn sorted(items: Vec<Value>, word: &str) -> Vec<Value> {
    let key = |item: &Value| -> String {
        let text = item["sortText"].as_str().or_else(|| item["label"].as_str());
        text.unwrap_or_default().to_owned()
    };
    let filter = |item: &Value| {
        let text = item["filterText"]
            .as_str()
            .or_else(|| item["label"].as_str());
        text.is_some_and(|text| matches(word, text))
    };
    let mut kept: Vec<(String, Value)> = (items.into_iter())
        .filter(filter)
        .map(|item| (key(&item), item))
        .collect();
    kept.sort_by(|a, b| a.0.cmp(&b.0));
    kept.into_iter().map(|(_, item)| item).collect()
}

/// `edits` as changes at their `offsets` (two each, in order): none when any is not a range of
/// the text, or they overlap each other or `around` (the item's own edit).
fn changes(
    edits: &[(Position, Position, String)],
    offsets: &[Option<usize>],
    around: Option<(u32, u32)>,
) -> Vec<CodeChange> {
    let unit = |at: Option<usize>| u32::try_from(at?).ok();
    // Two ends an edit, or none is a place of the text.
    if offsets.len() != edits.len() * 2 {
        return Vec::new();
    }
    let mut out: Vec<CodeChange> = Vec::with_capacity(edits.len());
    for ((_, _, text), &[start, end]) in edits.iter().zip(offsets.as_chunks::<2>().0) {
        let (Some(from), Some(to)) = (unit(start), unit(end)) else {
            return Vec::new();
        };
        if from > to {
            return Vec::new();
        }
        out.push(CodeChange {
            from,
            to,
            text: text.clone(),
        });
    }
    out.sort_by_key(|change| (change.from, change.to));
    let apart = out.windows(2).all(|pair| pair[0].to <= pair[1].from);
    let clear = around
        .is_none_or(|(from, to)| (out.iter()).all(|change| change.to <= from || change.from >= to));
    if apart && clear { out } else { Vec::new() }
}

/// The places each of `found` names, in order: its range's two ends, then its edits'.
fn places(found: &[Found]) -> Vec<Position> {
    let mut places = Vec::new();
    for item in found {
        places.extend(item.range.iter().flat_map(|&(start, end)| [start, end]));
        places.extend(item.edits.iter().flat_map(|&(start, end, _)| [start, end]));
    }
    places
}

/// `found` as the popup's items, their places at `offsets` ([`places`]'s): an item whose range
/// is not one around `at` (the cursor, `from` the typed word's start) is left out. At most
/// [`COMPLETION_ITEMS`] and [`BUDGET`] bytes as JSON; the items' raw values kept, and whether
/// some were cut.
fn placed(
    found: Vec<Found>,
    offsets: &[Option<usize>],
    (from, at): (u32, u32),
) -> (Vec<CompletionItem>, Vec<Value>, bool) {
    let unit = |at: Option<&Option<usize>>| u32::try_from((*at?)?).ok();
    let (mut items, mut raws, mut used, mut next) = (Vec::new(), Vec::new(), 0usize, 0);
    for item in found {
        let ends = if item.range.is_some() {
            let ends = (unit(offsets.get(next)), unit(offsets.get(next + 1)));
            next += 2;
            ends
        } else {
            (Some(from), Some(at))
        };
        let edits = offsets.get(next..next + item.edits.len() * 2);
        next += item.edits.len() * 2;
        // Places missing (never, as `places` counts them): the item is left out.
        let (Some(start), Some(end), Some(edits)) = (ends.0, ends.1, edits) else {
            continue;
        };
        if !(start <= at && at <= end) {
            continue;
        }
        let completion = CompletionItem {
            label: item.label,
            detail: item.detail,
            edit: CodeChange {
                from: start,
                to: end,
                text: item.text,
            },
            edits: changes(&item.edits, edits, Some((start, end))),
        };
        used = used.saturating_add(serde_json::to_vec(&completion).map_or(usize::MAX, |j| j.len()));
        if items.len() == COMPLETION_ITEMS || used > BUDGET {
            return (items, raws, true);
        }
        items.push(completion);
        raws.push(item.raw);
    }
    (items, raws, false)
}

/// What a completion asks its server about: where the typed word starts, the word, the text
/// just before the cursor (for a trigger character) and the cursor as a position.
struct Typed {
    from: usize,
    word: String,
    tail: Vec<u16>,
    position: Position,
}

/// The `context` of a completion asked at `typed` of a server whose trigger characters are
/// `triggers`: asked (Ctrl+Space, or a word typed that does not start with a digit), or
/// typed after a trigger character; `None` when there is nothing to complete.
fn context(typed: &Typed, triggers: &Value, explicit: bool) -> Option<Value> {
    let digit = typed.word.starts_with(|c: char| c.is_ascii_digit());
    if explicit || !(typed.word.is_empty() || digit) {
        return Some(json!({"triggerKind": 1}));
    }
    if !typed.word.is_empty() {
        return None;
    }
    let triggers = triggers.as_array().map_or(&[][..], Vec::as_slice);
    let trigger = triggers.iter().filter_map(Value::as_str).find(|t| {
        let units: Vec<u16> = t.encode_utf16().collect();
        !units.is_empty() && typed.tail.ends_with(&units)
    })?;
    Some(json!({"triggerKind": 2, "triggerCharacter": trigger}))
}

/// A `completions` for `id` with no items.
fn none(id: u64, from: u32) -> Option<Control> {
    Some(Control::Completions {
        id,
        from,
        items: Vec::new(),
        incomplete: false,
    })
}

/// `text` cut to at most [`COMPLETION_DOC_LIMIT`] bytes, on a character's boundary.
fn clip(mut text: String) -> String {
    text.truncate(text.floor_char_boundary(COMPLETION_DOC_LIMIT));
    text
}

/// An item's docs as Markdown: its detail as code of `language`, then its documentation (a
/// string being plain text, `MarkupContent` as hover's).
fn docs(item: &Value, language: &str) -> String {
    let detail = item["detail"].as_str().map(str::trim).unwrap_or_default();
    let documentation = match &item["documentation"] {
        Value::String(text) => plain_markdown(text),
        other => markdown(other),
    };
    let parts = [
        (!detail.is_empty()).then(|| fenced(language, detail)),
        (!documentation.is_empty()).then_some(documentation),
    ];
    clip(parts.into_iter().flatten().collect::<Vec<_>>().join("\n\n"))
}

impl Manager {
    /// `complete` `id` of the session `session`: the file's server's items at the offset `at`
    /// of its text at `seq`, `explicit` when the keymap asked. `None` when it was cancelled
    /// (before it started too) or the text moved past `seq` (before the server answered or
    /// after); no items when there is nothing to offer.
    pub async fn complete(
        &self,
        (session, seq): (u64, u64),
        (worktree, path): (&str, &str),
        (at, id): (u32, u64),
        explicit: bool,
    ) -> Option<Control> {
        if self.cancelled_early((session, id)) {
            return None;
        }
        let place = (worktree, path);
        let cursor = usize::try_from(at).unwrap_or(usize::MAX);
        let read = self.with_text((session, seq), place, |doc, language| {
            let before = doc.before(cursor);
            let from = word_start(before);
            let tail = &before[before.len().saturating_sub(8)..];
            let typed = Typed {
                from,
                word: String::from_utf16_lossy(&before[from..]),
                tail: tail.to_vec(),
                position: doc.position(cursor),
            };
            (typed, before.len(), language.to_owned())
        });
        let (typed, at, language) = match read {
            Ok(Some(found)) => found,
            Ok(None) => return none(id, at),
            Err(_) => return None,
        };
        // Within the text, which is at most `CODE_TEXT_LIMIT` units: both fit.
        let (from, at) = (
            u32::try_from(typed.from).unwrap_or(0),
            u32::try_from(at).unwrap_or(0),
        );
        let caps = self.capabilities(worktree, &language).unwrap_or_default();
        if !provides(&caps, "completionProvider") {
            return none(id, from);
        }
        let triggers = &caps["completionProvider"]["triggerCharacters"];
        let Some(context) = context(&typed, triggers, explicit) else {
            return none(id, from);
        };
        let params = json!({"position": typed.position.json(), "context": context});
        let params = params.as_object().cloned().unwrap_or_default();
        let asked = self.request((session, seq), place, METHOD, params, Some(id));
        let answer = match asked.await {
            Ok(answer) => answer,
            Err(QueryError::Cancelled | QueryError::Outdated) => return None,
            Err(_) => return none(id, from),
        };
        let (items, defaults, incomplete) = listed(answer);
        // Read only up to one past the most: whether there were more is all the rest says.
        // Thousands of items, and snippets read up to their budget: off the async workers.
        let found: Vec<Found> = tokio::task::block_in_place(|| {
            (sorted(items, &typed.word).into_iter())
                .filter_map(|item| found(item, &defaults))
                .take(COMPLETION_ITEMS + 1)
                .collect()
        });
        let places = places(&found);
        let offsets = self.with_text((session, seq), place, |doc, _| doc.offsets(&places));
        let Ok(Some(offsets)) = offsets else {
            return None;
        };
        // More than the most matched: typing on is to ask again, whatever `placed` left out.
        let more = found.len() > COMPLETION_ITEMS;
        let (items, raws, cut) = placed(found, &offsets, (from, at));
        let kept = Kept {
            id,
            worktree: worktree.to_owned(),
            path: path.to_owned(),
            items: raws,
        };
        self.state().completions.insert(session, kept);
        Some(Control::Completions {
            id,
            from,
            items,
            incomplete: incomplete || cut || more,
        })
    }

    /// `resolve_completion` `id` of the session `session`: the docs and further edits of item
    /// `index` of its completion `completion` of the file's text at `seq`, resolved by the
    /// server when it resolves items, else as the list gave it. Always answered but when it was
    /// cancelled: without further edits once the text moved past `seq`, empty when the item is
    /// not the session's last completion's or the file is not open.
    pub async fn resolve_completion(
        &self,
        (session, seq): (u64, u64),
        (worktree, path): (&str, &str),
        (completion, index): (u64, u32),
        id: u64,
    ) -> Option<Control> {
        if self.cancelled_early((session, id)) {
            return None;
        }
        let empty = Some(Control::CompletionDoc {
            id,
            markdown: String::new(),
            edits: Vec::new(),
        });
        let place = (worktree, path);
        let raw = {
            let state = self.state();
            let kept = state.completions.get(&session);
            let kept = kept.filter(|k| k.id == completion && k.worktree == worktree);
            let kept = kept.filter(|k| k.path == path);
            let index = usize::try_from(index).unwrap_or(usize::MAX);
            kept.and_then(|k| k.items.get(index).cloned())
        };
        // The docs are no text's: asked about the text as it is now, whatever `seq` was.
        let (Some(raw), Some((now, language))) = (raw, self.opened(session, place)) else {
            return empty;
        };
        let caps = self.capabilities(worktree, &language).unwrap_or_default();
        let resolves = caps["completionProvider"]["resolveProvider"] == true;
        let mut item = raw;
        if let (true, Value::Object(fields)) = (resolves, &mut item) {
            let asked = (fields.clone(), false, true);
            let resolved = self.ask((session, now), place, RESOLVE, asked, Some(id));
            match resolved.await {
                // The server's, over the list's: a field it left out stays as the list gave it.
                Ok(Value::Object(resolved)) => fields.extend(resolved),
                Err(QueryError::Cancelled) => return None,
                _ => {}
            }
        }
        // Its imports are places of the text at `seq`: none once it moved on.
        let edits = further(&item["additionalTextEdits"]);
        let ends: Vec<Position> = edits.iter().flat_map(|&(s, e, _)| [s, e]).collect();
        let offsets = self.with_text((session, seq), place, |doc, _| doc.offsets(&ends));
        let edits = match offsets {
            Ok(Some(offsets)) => changes(&edits, &offsets, None),
            _ => Vec::new(),
        };
        Some(Control::CompletionDoc {
            id,
            markdown: docs(&item, &language),
            edits,
        })
    }

    /// The session's last edit `seq` of the open file `path` of `worktree`, and its language;
    /// `None` when the session has it not open.
    fn opened(&self, session: u64, (worktree, path): (&str, &str)) -> Option<(u64, String)> {
        let state = self.state();
        let doc = state.docs.get(&(worktree.to_owned(), path.to_owned()))?;
        let seq = *doc.sessions.get(&session)?;
        Some((seq, doc.language.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn the_word_before_the_cursor_is_letters_digits_underscores_and_dollars() {
        assert_eq!(word_start(&units("let cons")), 4);
        assert_eq!(word_start(&units("a.$x_1")), 2);
        assert_eq!(word_start(&units("x.")), 2);
        assert_eq!(word_start(&units("")), 0);
        assert_eq!(word_start(&units("(éçã")), 1);
        // A character outside the Basic Multilingual Plane is two units, both of the word.
        assert_eq!(word_start(&units(" 𝒳y")), 1);
        assert_eq!(word_start(&units("a-b")), 2);
    }

    #[test]
    fn a_word_matches_a_label_with_its_characters_in_order_in_any_case() {
        assert!(matches("cons", "console"));
        assert!(matches("cons", "ConstantSourceNode"));
        assert!(matches("csn", "ConstantSourceNode"));
        assert!(matches("", "anything"));
        assert!(!matches("snoc", "console"));
        assert!(!matches("consoles", "console"));
        assert!(matches("É", "éclair"));
    }

    fn typed(before: &str) -> Typed {
        let units = units(before);
        let from = word_start(&units);
        Typed {
            from,
            word: String::from_utf16_lossy(&units[from..]),
            tail: units[units.len().saturating_sub(8)..].to_vec(),
            position: Position {
                line: 0,
                character: 0,
            },
        }
    }

    #[test]
    fn a_completion_is_asked_after_a_word_or_a_trigger_character_or_when_asked() {
        let triggers = json!([".", "::", "", 3]);
        let invoked = Some(json!({"triggerKind": 1}));
        assert_eq!(context(&typed("let co"), &triggers, false), invoked);
        assert_eq!(context(&typed("x = "), &triggers, true), invoked);
        assert_eq!(context(&typed("x = 12"), &triggers, true), invoked);
        let dot = json!({"triggerKind": 2, "triggerCharacter": "."});
        assert_eq!(context(&typed("a."), &triggers, false), Some(dot));
        let path = json!({"triggerKind": 2, "triggerCharacter": "::"});
        assert_eq!(context(&typed("std::"), &triggers, false), Some(path));
        // Nothing typed, a number, or a character that is no trigger.
        assert_eq!(context(&typed("x = "), &triggers, false), None);
        assert_eq!(context(&typed("x = 12"), &triggers, false), None);
        assert_eq!(context(&typed("a("), &triggers, false), None);
        assert_eq!(context(&typed("a."), &json!(null), false), None);
    }

    #[test]
    fn an_answer_is_a_list_or_a_completion_list() {
        let (items, defaults, incomplete) = listed(json!([{"label": "a"}]));
        assert_eq!((items.len(), defaults, incomplete), (1, Value::Null, false));
        let list = json!({"isIncomplete": true, "items": [{"label": "a"}, {"label": "b"}],
            "itemDefaults": {"insertTextFormat": 2}});
        let (items, defaults, incomplete) = listed(list);
        assert_eq!(items.len(), 2);
        assert_eq!(defaults, json!({"insertTextFormat": 2}));
        assert!(incomplete);
        let odd = json!({"isIncomplete": "yes", "items": "none"});
        assert_eq!(listed(odd), (Vec::new(), Value::Null, false));
        assert_eq!(listed(json!(null)), (Vec::new(), Value::Null, false));
    }

    #[test]
    fn the_items_the_word_matches_keep_the_servers_order() {
        let items = vec![
            json!({"label": "console", "sortText": "15"}),
            json!({"label": "const", "sortText": "11"}),
            json!({"label": "ConstantSourceNode", "sortText": "15"}),
            json!({"label": "zebra", "sortText": "00"}),
            json!({"label": "x", "filterText": "construct"}),
            json!({"label": 3}),
        ];
        let labels: Vec<Value> = (sorted(items, "cons").into_iter())
            .map(|item| item["label"].clone())
            .collect();
        let expected = [
            json!("const"),
            json!("console"),
            json!("ConstantSourceNode"),
            json!("x"),
        ];
        assert_eq!(labels, expected);
    }

    fn at(line: u32, character: u32) -> Value {
        json!({"line": line, "character": character})
    }

    fn edit(from: (u32, u32), to: (u32, u32), text: &str) -> Value {
        json!({"range": {"start": at(from.0, from.1), "end": at(to.0, to.1)}, "newText": text})
    }

    fn p(character: u32) -> Position {
        Position { line: 0, character }
    }

    #[test]
    fn an_items_text_is_its_edit_or_its_insert_text_or_its_label_made_plain() {
        let none = Value::Null;
        let item = found(
            json!({"label": " con\u{200B}sole ", "detail": "var c"}),
            &none,
        );
        let item = item.unwrap();
        assert_eq!(item.label, "console");
        assert_eq!(item.text, " con\u{200B}sole ");
        assert_eq!((item.detail.as_deref(), item.range), (Some("var c"), None));
        let snippet = json!({"label": "log", "insertText": "log(${1:x})", "insertTextFormat": 2});
        assert_eq!(found(snippet, &none).unwrap().text, "log(x)");
        let defaults = json!({"insertTextFormat": 2});
        let snippet = json!({"label": "f", "insertText": "f($0)"});
        assert_eq!(found(snippet, &defaults).unwrap().text, "f()");
        let plain_too = json!({"label": "f", "insertText": "f($0)", "insertTextFormat": 1});
        assert_eq!(found(plain_too, &defaults).unwrap().text, "f($0)");
        let edited = json!({"label": "a", "textEdit": edit((0, 1), (0, 3), "abc")});
        let item = found(edited, &none).unwrap();
        let range = Some((p(1), p(3)));
        assert_eq!((item.text.as_str(), item.range), ("abc", range));
        let replace = json!({"label": "a", "textEdit": {"newText": "b",
            "insert": {"start": at(0, 1), "end": at(0, 3)},
            "replace": {"start": at(0, 1), "end": at(0, 5)}}});
        assert_eq!(found(replace, &none).unwrap().range, range);
        // The list's default range, its text then `textEditText` when there is one.
        let defaults = json!({"editRange": {"insert": {"start": at(0, 1), "end": at(0, 3)},
            "replace": {"start": at(0, 1), "end": at(0, 9)}}});
        let item = found(json!({"label": "a", "textEditText": "t"}), &defaults).unwrap();
        assert_eq!((item.text.as_str(), item.range), ("t", range));
        let defaults = json!({"editRange": {"start": at(0, 1), "end": at(0, 3)}});
        let item = found(json!({"label": "a", "insertText": "i"}), &defaults).unwrap();
        assert_eq!((item.text.as_str(), item.range), ("i", range));
        // `textEditText` without a default range is not an edit's.
        let item = found(json!({"label": "a", "textEditText": "t"}), &none).unwrap();
        assert_eq!(item.text, "a");
    }

    #[test]
    fn an_item_that_cannot_be_shown_or_applied_is_left_out() {
        let none = Value::Null;
        let no_text = json!({"range": {"start": at(0, 0), "end": at(0, 0)}});
        for bad in [
            json!({"detail": "no label"}),
            json!({"label": "\u{200B}"}),
            json!({"label": "a", "textEdit": {"newText": "x"}}),
            json!({"label": "a", "textEdit": {"range": {"start": at(0, 0)}, "newText": "x"}}),
            json!({"label": "a", "textEdit": no_text}),
            json!({"label": "a", "insertText": "x".repeat(COMPLETION_TEXT + 1)}),
            json!({"label": "a", "insertText": "${1:x}".repeat(COMPLETION_TEXT),
                "insertTextFormat": 2}),
        ] {
            assert!(found(bad.clone(), &none).is_none(), "{bad}");
        }
        let bad_default = json!({"editRange": {"start": at(0, 0)}});
        assert!(found(json!({"label": "a"}), &bad_default).is_none());
        let longest = json!({"label": "a", "insertText": "x".repeat(COMPLETION_TEXT)});
        assert!(found(longest, &none).is_some());
    }

    #[test]
    fn labels_and_details_are_clipped_and_a_detail_may_come_from_label_details() {
        let none = Value::Null;
        let long = json!({"label": "l".repeat(COMPLETION_LABEL + 5), "detail": "d".repeat(500)});
        let item = found(long, &none).unwrap();
        assert_eq!(item.label.chars().count(), COMPLETION_LABEL);
        assert!(item.label.ends_with('…'));
        assert_eq!(item.detail.unwrap().chars().count(), COMPLETION_DETAIL);
        let described =
            json!({"label": "a", "labelDetails": {"detail": "(x)", "description": "mod"}});
        assert_eq!(
            found(described, &none).unwrap().detail.as_deref(),
            Some("mod")
        );
        let signature = json!({"label": "a", "labelDetails": {"detail": "(x)"}});
        assert_eq!(
            found(signature, &none).unwrap().detail.as_deref(),
            Some("(x)")
        );
        let blank = json!({"label": "a", "detail": "  "});
        assert_eq!(found(blank, &none).unwrap().detail, None);
    }

    #[test]
    fn further_edits_are_kept_only_all_together_within_their_limits() {
        let one = edit((0, 0), (0, 0), "import x;\n");
        assert_eq!(further(&json!([one.clone()])).len(), 1);
        assert_eq!(further(&json!(null)).len(), 0);
        let most = vec![one.clone(); COMPLETION_EDITS];
        assert_eq!(further(&json!(most)).len(), COMPLETION_EDITS);
        let more = vec![one.clone(); COMPLETION_EDITS + 1];
        assert!(further(&json!(more)).is_empty());
        let longest = edit((0, 0), (0, 0), &"x".repeat(COMPLETION_TEXT));
        assert_eq!(further(&json!([longest])).len(), 1);
        let long = edit((0, 0), (0, 0), &"x".repeat(COMPLETION_TEXT + 1));
        assert!(further(&json!([one.clone(), long])).is_empty());
        assert!(further(&json!([one, {"newText": "x"}])).is_empty());
        let no_text = json!({"range": {"start": at(0, 0), "end": at(0, 0)}});
        assert!(further(&json!([no_text])).is_empty());
    }

    fn change(from: u32, to: u32) -> CodeChange {
        let text = "t".to_owned();
        CodeChange { from, to, text }
    }

    #[test]
    fn further_edits_are_taken_sorted_inside_the_text_and_apart() {
        let edits = |n: usize| vec![(p(0), p(0), "t".to_owned()); n];
        let some = Some;
        // Sorted by place.
        let offsets = [some(5), some(6), some(0), some(2)];
        let sorted = [change(0, 2), change(5, 6)];
        assert_eq!(changes(&edits(2), &offsets, None), sorted);
        // Outside the text, backwards, or overlapping each other: none.
        let outside = [some(0), None, some(3), some(4)];
        assert!(changes(&edits(2), &outside, None).is_empty());
        let outside = [some(0), some(1), None, some(4)];
        assert!(changes(&edits(2), &outside, None).is_empty());
        assert!(changes(&edits(1), &[some(3), some(2)], None).is_empty());
        let overlapping = [some(0), some(3), some(2), some(4)];
        assert!(changes(&edits(2), &overlapping, None).is_empty());
        // Places not two an edit: none.
        assert!(changes(&edits(2), &[some(0), some(1), some(2)], None).is_empty());
        assert!(changes(&edits(1), &[some(0), some(1), some(2), some(3)], None).is_empty());
        // Touching is apart.
        let touching = [some(0), some(2), some(2), some(4)];
        assert_eq!(changes(&edits(2), &touching, None).len(), 2);
        // Over the item's own edit: none; next to it, kept.
        let around = Some((4, 6));
        assert!(changes(&edits(1), &[some(3), some(5)], around).is_empty());
        assert!(changes(&edits(1), &[some(5), some(7)], around).is_empty());
        assert!(changes(&edits(1), &[some(4), some(6)], around).is_empty());
        assert_eq!(changes(&edits(1), &[some(0), some(4)], around).len(), 1);
        assert_eq!(changes(&edits(1), &[some(6), some(6)], around).len(), 1);
    }

    fn item(range: Option<(u32, u32)>, edits: usize) -> Found {
        Found {
            raw: json!({"label": "x"}),
            label: "x".into(),
            detail: None,
            text: "x".into(),
            range: range.map(|(a, b)| (p(a), p(b))),
            edits: vec![(p(0), p(0), "i".to_owned()); edits],
        }
    }

    #[test]
    fn items_are_placed_around_the_cursor_up_to_their_most() {
        let found = vec![
            item(None, 1),
            item(Some((1, 3)), 0),
            item(Some((3, 4)), 0),
            item(Some((0, 1)), 0),
            item(None, 0),
        ];
        assert_eq!(places(&found).len(), 8);
        let offsets = [
            Some(0),
            Some(0),
            Some(1),
            Some(3),
            Some(3),
            Some(4),
            Some(0),
            Some(1),
        ];
        let (items, raws, cut) = placed(found, &offsets, (1, 3));
        // The fourth (0–1) does not reach the cursor.
        assert_eq!((items.len(), raws.len(), cut), (4, 4, false));
        let typed = CodeChange {
            from: 1,
            to: 3,
            text: "x".into(),
        };
        assert_eq!(items[0].edit, typed);
        let import = CodeChange {
            from: 0,
            to: 0,
            text: "i".into(),
        };
        assert_eq!(items[0].edits, [import]);
        assert_eq!(items[1].edit, typed);
        assert_eq!((items[2].edit.from, items[2].edit.to), (3, 4));
        assert_eq!((items[3].edit.clone(), items[3].edits.len()), (typed, 0));
        // An item's range is read past the edits of the one before it.
        let two = vec![item(None, 1), item(Some((1, 3)), 0)];
        let (items, _, _) = placed(two, &[Some(0), Some(0), Some(1), Some(3)], (1, 3));
        assert_eq!(items.len(), 2);
        // Places missing (never, as `places` counts them): left out, never a panic.
        assert!(placed(vec![item(None, 1)], &[Some(0)], (1, 3)).0.is_empty());
        assert!(
            placed(vec![item(Some((1, 3)), 0)], &[], (1, 3))
                .0
                .is_empty()
        );
        // A range outside the text is left out too.
        let (items, _, _) = placed(vec![item(Some((0, 1)), 0)], &[None, Some(3)], (1, 3));
        assert!(items.is_empty());
        let (items, _, _) = placed(vec![item(Some((0, 1)), 0)], &[Some(1), None], (1, 3));
        assert!(items.is_empty());
        let many: Vec<Found> = (0..=COMPLETION_ITEMS).map(|_| item(None, 0)).collect();
        let (items, raws, cut) = placed(many, &[], (0, 0));
        let most = (COMPLETION_ITEMS, COMPLETION_ITEMS, true);
        assert_eq!((items.len(), raws.len(), cut), most);
        let exactly: Vec<Found> = (0..COMPLETION_ITEMS).map(|_| item(None, 0)).collect();
        assert!(!placed(exactly, &[], (0, 0)).2);
    }

    #[test]
    fn items_are_cut_at_the_budget() {
        let big = |_| Found {
            raw: Value::Null,
            label: "x".into(),
            detail: Some("d".repeat(COMPLETION_DETAIL)),
            // Six bytes each as JSON writes them (`\u0001`).
            text: "\u{1}".repeat(COMPLETION_TEXT),
            range: None,
            edits: Vec::new(),
        };
        let all = (0..COMPLETION_ITEMS).map(big).collect();
        let (items, raws, cut) = placed(all, &[], (0, 0));
        assert!(cut);
        assert_eq!(raws.len(), items.len());
        let size = serde_json::to_vec(&items).unwrap().len();
        assert!(size <= BUDGET && size > BUDGET - 30_000, "{size}");
        // Exactly the budget is kept whole; a byte more is cut.
        let sized = |text: String| Found {
            raw: Value::Null,
            label: "x".into(),
            detail: None,
            text,
            range: None,
            edits: Vec::new(),
        };
        let one = |text: &str| {
            let item = CompletionItem {
                label: "x".into(),
                detail: None,
                edit: CodeChange {
                    from: 0,
                    to: 0,
                    text: text.into(),
                },
                edits: Vec::new(),
            };
            serde_json::to_vec(&item).unwrap().len()
        };
        let big = "\u{1}".repeat(COMPLETION_TEXT);
        let full = BUDGET / one(&big);
        let rest = BUDGET - full * one(&big) - one("");
        let exact = |extra: usize| {
            let mut all: Vec<Found> = (0..full).map(|_| sized(big.clone())).collect();
            all.push(sized("a".repeat(rest + extra)));
            placed(all, &[], (0, 0))
        };
        let (items, _, cut) = exact(0);
        assert_eq!((items.len(), cut), (full + 1, false));
        let (items, _, cut) = exact(1);
        assert_eq!((items.len(), cut), (full, true));
    }

    #[test]
    fn docs_are_the_detail_as_code_then_the_documentation_clipped() {
        let markdown = json!({"kind": "markdown", "value": "**A**"});
        let item = json!({"detail": " fn a() ", "documentation": markdown});
        assert_eq!(docs(&item, "rust"), "```rust\nfn a()\n```\n\n**A**");
        let plain_text = json!({"documentation": "a < b"});
        assert_eq!(docs(&plain_text, "rust"), "a \\< b");
        assert_eq!(docs(&json!({"detail": ""}), "rust"), "");
        let big = json!({"documentation": {"kind": "markdown", "value": "€".repeat(20_000)}});
        assert_eq!(docs(&big, "x").len(), COMPLETION_DOC_LIMIT / 3 * 3);
    }
}

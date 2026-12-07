//! The occurrences of the symbol under the editor's cursor (30.2b, spike §5.2): the file's
//! server's `textDocument/documentHighlight`, its ranges turned into offsets of the text the
//! service keeps (the editor's own, whatever line breaks LSP counts). When no server answers
//! for the file, the answer says so (`source` `text`) and the editor finds the whole-word
//! matches itself (Q3).

use hive_protocol::{CodeRange, CodeSource, Control, OCCURRENCES_LIMIT};
use serde_json::{Value, json};

use super::text::{Doc, Position};
use super::{Manager, QueryError, capped};

/// Whether a server's `capabilities` (its answer to `initialize`) offer `provider`: `true` or
/// its options; absent, `false` or anything else is no.
pub fn provides(capabilities: &Value, provider: &str) -> bool {
    matches!(
        capabilities.get(provider),
        Some(Value::Bool(true) | Value::Object(_))
    )
}

/// The LSP position `value` (`{line, character}`), `None` when it is not one.
fn position(value: &Value) -> Option<Position> {
    let number = |key: &str| u32::try_from(value[key].as_u64()?).ok();
    Some(Position {
        line: number("line")?,
        character: number("character")?,
    })
}

/// The range of the document highlight `item` in `doc`, `None` when it is not one of its text.
fn range(doc: &Doc, item: &Value) -> Option<CodeRange> {
    let offset = |key: &str| u32::try_from(doc.offset(position(&item["range"][key])?)?).ok();
    let (from, to) = (offset("start")?, offset("end")?);
    (from <= to).then_some(CodeRange { from, to })
}

impl Manager {
    /// `f` of the file `path` of `worktree`'s text and language, the session `session` having
    /// it open at `seq`: `None` when it has not (or no server may see its text), refused as
    /// [`QueryError::Outdated`] when the text moved past `seq`.
    fn with_text<T>(
        &self,
        (session, seq): (u64, u64),
        (worktree, path): (&str, &str),
        f: impl FnOnce(&Doc, &str) -> T,
    ) -> Result<Option<T>, QueryError> {
        let state = self.state();
        let Some(doc) = state.docs.get(&(worktree.to_owned(), path.to_owned())) else {
            return Ok(None);
        };
        match doc.sessions.get(&session) {
            Some(&last) if last != seq => Err(QueryError::Outdated),
            Some(_) => Ok(doc.text.as_ref().map(|text| f(text, &doc.language))),
            None => Ok(None),
        }
    }

    /// `find_occurrences` `id` of the session `session`: the symbol at the offset `at` of the
    /// file's text at `seq`. `None` when the text moved past `seq`, before the server answered
    /// or after (an answer about another text), or the file closed meanwhile.
    pub async fn occurrences(
        &self,
        (session, seq): (u64, u64),
        (worktree, path): (&str, &str),
        at: u32,
        id: u64,
    ) -> Option<Control> {
        let answer = |ranges, source| Some(Control::Occurrences { id, ranges, source });
        let text = || answer(Vec::new(), CodeSource::Text);
        let place = (worktree, path);
        let at = usize::try_from(at).unwrap_or(usize::MAX);
        let found = self.with_text((session, seq), place, |doc, language| {
            (doc.position(at), language.to_owned())
        });
        let (position, language) = match found {
            Ok(Some(found)) => found,
            Ok(None) => return text(),
            Err(_) => return None,
        };
        let caps = self.capabilities(worktree, &language);
        if !caps.is_some_and(|caps| provides(&caps, "documentHighlightProvider")) {
            return text();
        }
        let params = json!({"position": position.json()});
        let params = params.as_object().cloned().unwrap_or_default();
        let method = "textDocument/documentHighlight";
        let value = match self
            .request((session, seq), place, method, params, Some(id))
            .await
        {
            Ok(value) => value,
            // Outdated only if an edit came between the two looks at `seq` just above; the app
            // drops an answer to a query it no longer waits for.
            Err(_) => return text(),
        };
        let (items, _) = capped(value, OCCURRENCES_LIMIT);
        let ranges = self.with_text((session, seq), place, |doc, _| {
            items
                .iter()
                .filter_map(|item| range(doc, item))
                .collect::<Vec<_>>()
        });
        answer(ranges.ok()??, CodeSource::Server)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_provider_is_true_or_its_options() {
        let caps = json!({"a": true, "b": {}, "c": false, "d": null, "e": 1});
        assert!(provides(&caps, "a"));
        assert!(provides(&caps, "b"));
        for no in ["c", "d", "e", "f"] {
            assert!(!provides(&caps, no), "{no}");
        }
        assert!(!provides(&json!(null), "a"));
    }

    #[test]
    fn a_highlight_is_a_range_of_the_text_or_nothing() {
        let doc = Doc::new("ab\ncd");
        let item = |start: Value, end: Value| json!({"range": {"start": start, "end": end}});
        let at = |line: u64, character: u64| json!({"line": line, "character": character});
        assert_eq!(
            range(&doc, &item(at(1, 0), at(1, 2))),
            Some(CodeRange { from: 3, to: 5 })
        );
        assert_eq!(
            range(&doc, &item(at(0, 1), at(0, 1))),
            Some(CodeRange { from: 1, to: 1 })
        );
        // Backwards, past the text, or not positions.
        assert_eq!(range(&doc, &item(at(1, 1), at(1, 0))), None);
        assert_eq!(range(&doc, &item(at(2, 0), at(2, 1))), None);
        assert_eq!(range(&doc, &item(at(0, 0), at(0, 3))), None);
        assert_eq!(range(&doc, &item(json!(1), at(0, 1))), None);
        assert_eq!(range(&doc, &item(at(0, 0), json!({"line": 0}))), None);
        let huge = at(u64::from(u32::MAX) + 1, 0);
        assert_eq!(range(&doc, &item(huge.clone(), huge)), None);
        assert_eq!(range(&doc, &json!({})), None);
    }
}

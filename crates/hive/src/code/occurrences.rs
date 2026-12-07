//! The occurrences of the symbol under the editor's cursor (30.2b, spike §5.2): the file's
//! server's `textDocument/documentHighlight`, its ranges turned into offsets of the text the
//! service keeps (the editor's own, whatever line breaks LSP counts). When no server answers
//! for the file, the answer says so (`source` `text`) and the editor finds the whole-word
//! matches itself (Q3).

use hive_protocol::{CodeRange, CodeSource, Control, OCCURRENCES_LIMIT};
use serde_json::{Value, json};

use super::text::{Doc, Position};
use super::{Manager, QueryError, capped, provides};

/// The LSP position `value` (`{line, character}`), `None` when it is not one.
pub(super) fn position(value: &Value) -> Option<Position> {
    let number = |key: &str| u32::try_from(value[key].as_u64()?).ok();
    Some(Position {
        line: number("line")?,
        character: number("character")?,
    })
}

/// The ranges of the document highlights `items` in `doc`, the text's lines counted once; one
/// that is not a range of its text is left out.
fn ranges(doc: &Doc, items: &[Value]) -> Vec<CodeRange> {
    let ends = |item: &Value| {
        let range = &item["range"];
        Some((position(&range["start"])?, position(&range["end"])?))
    };
    let found: Vec<(Position, Position)> = items.iter().filter_map(ends).collect();
    let flat: Vec<Position> = found
        .iter()
        .flat_map(|&(start, end)| [start, end])
        .collect();
    let offsets = doc.offsets(&flat);
    let unit = |at: Option<usize>| u32::try_from(at?).ok();
    (offsets.chunks(2))
        .filter_map(|pair| Some((unit(pair[0])?, unit(pair[1])?)))
        .filter(|(from, to)| from <= to)
        .map(|(from, to)| CodeRange { from, to })
        .collect()
}

impl Manager {
    /// `find_occurrences` `id` of the session `session`: the symbol at the offset `at` of the
    /// file's text at `seq`. `None` when it was cancelled (before it started too, whatever
    /// answers it: a server or text), the text moved past `seq` (before the server answered or
    /// after: an answer about another text), or the file closed meanwhile.
    pub async fn occurrences(
        &self,
        (session, seq): (u64, u64),
        (worktree, path): (&str, &str),
        at: u32,
        id: u64,
    ) -> Option<Control> {
        if self.cancelled_early((session, id)) {
            return None;
        }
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
            Err(QueryError::Cancelled | QueryError::Outdated) => return None,
            Err(_) => return text(),
        };
        let (items, _) = capped(value, OCCURRENCES_LIMIT);
        let found = self.with_text((session, seq), place, |doc, _| ranges(doc, &items));
        answer(found.ok()??, CodeSource::Server)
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
    fn highlights_are_ranges_of_the_text_or_left_out() {
        let doc = Doc::new("ab\ncd");
        let item = |start: Value, end: Value| json!({"range": {"start": start, "end": end}});
        let at = |line: u64, character: u64| json!({"line": line, "character": character});
        let one = |item: Value| ranges(&doc, &[item]);
        assert_eq!(
            ranges(&doc, &[item(at(1, 0), at(1, 2)), item(at(0, 1), at(0, 1))]),
            vec![CodeRange { from: 3, to: 5 }, CodeRange { from: 1, to: 1 }]
        );
        // Backwards, past the text, or not positions.
        assert_eq!(one(item(at(1, 1), at(1, 0))), vec![]);
        assert_eq!(one(item(at(2, 0), at(2, 1))), vec![]);
        assert_eq!(one(item(at(0, 0), at(0, 3))), vec![]);
        assert_eq!(one(item(json!(1), at(0, 1))), vec![]);
        assert_eq!(one(item(at(0, 0), json!({"line": 0}))), vec![]);
        let huge = at(u64::from(u32::MAX) + 1, 0);
        assert_eq!(one(item(huge.clone(), huge)), vec![]);
        assert_eq!(one(json!({})), vec![]);
        // One left out keeps the others' pairs.
        let mixed = [
            item(at(9, 0), at(9, 1)),
            json!({}),
            item(at(1, 1), at(1, 2)),
        ];
        assert_eq!(ranges(&doc, &mixed), vec![CodeRange { from: 4, to: 5 }]);
    }
}

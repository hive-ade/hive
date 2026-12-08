//! Hover (30.4a, spike §8): the server's type and docs for the name under the pointer, as
//! Markdown (`textDocument/hover`). A server's answer is untrusted: its `MarkedString`s,
//! `MarkupContent` and plain text are all made Markdown and clipped to [`HOVER_LIMIT`] bytes.

use hive_protocol::{CodeRange, HOVER_LIMIT};
use serde_json::{Map, Value};

use super::text::Position;
use super::{Manager, provides};

impl Manager {
    /// `hover` of the session `session`: the Markdown of the name at the UTF-16 offset `at` of
    /// its open file `path` of `worktree`, in its text at `seq`, and the name's range; `id`
    /// lets [`Manager::cancel`] end it. Empty when there is nothing to show: no server, one
    /// that cannot hover, a text that moved past `seq`, a failure, or a cancel (before it
    /// started too).
    pub async fn hover(
        &self,
        (session, seq): (u64, u64),
        (worktree, path): (&str, &str),
        at: u32,
        id: u64,
    ) -> (String, Option<CodeRange>) {
        if self.cancelled_early((session, id)) {
            return (String::new(), None);
        }
        let Some(position) = self.hover_position((session, seq), (worktree, path), at) else {
            return (String::new(), None);
        };
        let params = Map::from_iter([("position".to_owned(), position.json())]);
        let method = "textDocument/hover";
        let asked = self.request((session, seq), (worktree, path), method, params, Some(id));
        let Ok(answer) = asked.await else {
            return (String::new(), None);
        };
        let range = self.hover_range((session, seq), (worktree, path), &answer["range"]);
        (clip(markdown(&answer["contents"])), range)
    }

    /// The LSP position of `at` in the session's text at `seq`, when its server can hover.
    fn hover_position(
        &self,
        (session, seq): (u64, u64),
        (worktree, path): (&str, &str),
        at: u32,
    ) -> Option<Position> {
        let at = usize::try_from(at).ok()?;
        let found = self.with_text((session, seq), (worktree, path), |doc, language| {
            (doc.position(at), language.to_owned())
        });
        let (position, language) = found.ok()??;
        let caps = self.capabilities(worktree, &language)?;
        provides(&caps, "hoverProvider").then_some(position)
    }

    /// The answer's `range` as offsets of the session's text, while it is still the one at
    /// `seq`.
    pub(super) fn hover_range(
        &self,
        (session, seq): (u64, u64),
        (worktree, path): (&str, &str),
        range: &Value,
    ) -> Option<CodeRange> {
        let ends = [position(&range["start"])?, position(&range["end"])?];
        let found = self.with_text((session, seq), (worktree, path), |text, _| {
            text.offsets(&ends)
        });
        let unit = |at: Option<usize>| u32::try_from(at?).ok();
        let offsets = found.ok()??;
        let (from, to) = (unit(offsets[0])?, unit(offsets[1])?);
        (from <= to).then_some(CodeRange { from, to })
    }
}

/// An LSP `{line, character}`.
fn position(value: &Value) -> Option<Position> {
    let number = |key: &str| u32::try_from(value[key].as_u64()?).ok();
    Some(Position {
        line: number("line")?,
        character: number("character")?,
    })
}

/// A hover's `contents` as Markdown: a `MarkedString` (Markdown, or `{language, value}` code),
/// a list of them (one paragraph each), or `MarkupContent` (`markdown`, or `plaintext` with its
/// Markdown escaped and its lines kept). Anything else is empty.
pub(super) fn markdown(contents: &Value) -> String {
    match contents {
        Value::String(text) => text.clone(),
        Value::Array(items) => {
            let parts = items.iter().map(markdown).filter(|part| !part.is_empty());
            parts.collect::<Vec<_>>().join("\n\n")
        }
        Value::Object(fields) => {
            let value = fields.get("value").and_then(Value::as_str).unwrap_or("");
            match (fields.get("kind"), fields.get("language")) {
                (Some(kind), _) if kind == "plaintext" => plain(value),
                (Some(_), _) => value.to_owned(),
                (None, Some(Value::String(language))) => fenced(language, value),
                (None, _) => value.to_owned(),
            }
        }
        _ => String::new(),
    }
}

/// `value` as a fenced code block of `language` (only its word characters), its fence longer
/// than any run of backticks in it.
pub(super) fn fenced(language: &str, value: &str) -> String {
    let language: String = (language.chars())
        .filter(|c| c.is_ascii_alphanumeric() || "-_+.#".contains(*c))
        .collect();
    let longest = (value.split(|c| c != '`').map(str::len).max()).unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    format!("{fence}{language}\n{value}\n{fence}")
}

/// Plain text as Markdown that shows it as it is: every ASCII punctuation escaped, each line
/// break a hard one (its trailing ones dropped: a hard break ending the text shows as a `\`).
pub(super) fn plain(text: &str) -> String {
    let escaped = text.trim_end_matches(['\n', '\r']).lines().map(|line| {
        let mut out = String::with_capacity(line.len());
        for c in line.chars() {
            if c.is_ascii_punctuation() {
                out.push('\\');
            }
            out.push(c);
        }
        out
    });
    escaped.collect::<Vec<_>>().join("\\\n")
}

/// `text` cut to at most [`HOVER_LIMIT`] bytes, on a character's boundary.
fn clip(mut text: String) -> String {
    text.truncate(text.floor_char_boundary(HOVER_LIMIT));
    text
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn every_kind_of_contents_is_made_markdown() {
        assert_eq!(markdown(&json!("**x**: number")), "**x**: number");
        let code = json!({"language": "rust", "value": "fn x()"});
        assert_eq!(markdown(&code), "```rust\nfn x()\n```");
        let list = json!(["first", "", {"language": "ts", "value": "let x"}, 3]);
        assert_eq!(markdown(&list), "first\n\n```ts\nlet x\n```");
        let md = json!({"kind": "markdown", "value": "# T\n<b>x</b>"});
        assert_eq!(markdown(&md), "# T\n<b>x</b>");
        let plain = json!({"kind": "plaintext", "value": "a < b * c\nnext_line\r\n\nend"});
        assert_eq!(markdown(&plain), "a \\< b \\* c\\\nnext\\_line\\\n\\\nend");
        // A MarkedString object without a language, an unknown kind: their value.
        assert_eq!(markdown(&json!({"value": "v"})), "v");
        assert_eq!(markdown(&json!({"kind": "html", "value": "v"})), "v");
        assert_eq!(markdown(&json!({"kind": "plaintext"})), "");
        // Its trailing line breaks dropped: no stray `\` at its end.
        let trailing = json!({"kind": "plaintext", "value": "a\n\n\r\n"});
        assert_eq!(markdown(&trailing), "a");
        let inside = json!({"kind": "plaintext", "value": "a\n\nb\n"});
        assert_eq!(markdown(&inside), "a\\\n\\\nb");
        for nothing in [json!(null), json!(1), json!(true), json!([])] {
            assert_eq!(markdown(&nothing), "");
        }
    }

    #[test]
    fn a_code_block_is_never_left_by_its_text_or_language() {
        let tricky = json!({"language": "rust\n```\n<script>", "value": "a ```` b `"});
        assert_eq!(markdown(&tricky), "`````rustscript\na ```` b `\n`````");
        let short = json!({"language": "c++", "value": "``x"});
        assert_eq!(markdown(&short), "```c++\n``x\n```");
    }

    #[test]
    fn a_hover_is_clipped_on_a_character_boundary() {
        assert_eq!(clip("x".repeat(HOVER_LIMIT)).len(), HOVER_LIMIT);
        assert_eq!(clip("x".repeat(HOVER_LIMIT + 1)).len(), HOVER_LIMIT);
        // Three bytes a character: 10,922 of them fit, the next would cross the limit.
        let euros = clip("€".repeat(HOVER_LIMIT));
        assert_eq!(euros.len(), HOVER_LIMIT / 3 * 3);
        assert_eq!(clip("short".into()), "short");
    }

    #[test]
    fn a_position_needs_both_numbers_within_u32() {
        let at = position(&json!({"line": 2, "character": 5}));
        assert_eq!(
            at,
            Some(Position {
                line: 2,
                character: 5
            })
        );
        assert_eq!(position(&json!({"line": 2})), None);
        assert_eq!(position(&json!({"line": -1, "character": 0})), None);
        assert_eq!(position(&json!({"line": 1u64 << 32, "character": 0})), None);
    }
}

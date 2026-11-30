//! An open file's buffer as the service keeps it for its language server (30.2a, spike §6.5):
//! the text in UTF-16 code units, the editor's and LSP's offsets, so a change is applied
//! without converting, and LSP positions (`{line, character}`) are counted from it.

use hive_protocol::{CODE_TEXT_LIMIT, CodeChange};
use serde_json::{Value, json};

/// An open file's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Doc {
    units: Vec<u16>,
}

/// An LSP position: the line (0-based, after `\n`, `\r\n` or `\r`) and the UTF-16 offset in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub line: u32,
    pub character: u32,
}

impl Position {
    pub fn json(self) -> Value {
        json!({"line": self.line, "character": self.character})
    }
}

impl Doc {
    pub fn new(text: &str) -> Self {
        Self {
            units: text.encode_utf16().collect(),
        }
    }

    pub fn text(&self) -> String {
        String::from_utf16_lossy(&self.units)
    }

    /// The position of the offset `at` (at most the text's length).
    pub fn position(&self, at: usize) -> Position {
        let at = at.min(self.units.len());
        let (mut line, mut start) = (0u32, 0usize);
        for (i, &unit) in self.units[..at].iter().enumerate() {
            let next = self.units.get(i + 1);
            // `\r\n` is one break, counted at its `\n`.
            let breaks =
                unit == u16::from(b'\n') || (unit == u16::from(b'\r') && next != Some(&10));
            if breaks {
                line += 1;
                start = i + 1;
            }
        }
        let character = u32::try_from(at - start).unwrap_or(u32::MAX);
        Position { line, character }
    }

    /// Applies `change`; its LSP range in the text before it. Refused, with the text unchanged,
    /// when it is outside the text or would take it past [`CODE_TEXT_LIMIT`] units.
    pub fn apply(&mut self, change: &CodeChange) -> Result<(Position, Position), String> {
        let (from, to) = (change.from as usize, change.to as usize);
        if from > to || to > self.units.len() {
            return Err(format!(
                "a change from {from} to {to} in a text of {}",
                self.units.len()
            ));
        }
        let text: Vec<u16> = change.text.encode_utf16().collect();
        if self.units.len() - (to - from) + text.len() > CODE_TEXT_LIMIT {
            return Err("the text grew past 1 MiB".to_owned());
        }
        let range = (self.position(from), self.position(to));
        self.units.splice(from..to, text);
        Ok(range)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(from: u32, to: u32, text: &str) -> CodeChange {
        CodeChange {
            from,
            to,
            text: text.to_owned(),
        }
    }

    fn at(line: u32, character: u32) -> Position {
        Position { line, character }
    }

    #[test]
    fn positions_count_every_kind_of_line_break_once_and_utf16_units() {
        let doc = Doc::new("a\nbc\r\nd\re😀f");
        let positions: Vec<Position> = (0..=13).map(|i| doc.position(i)).collect();
        let expected = [
            at(0, 0),
            at(0, 1),
            at(1, 0),
            at(1, 1),
            at(1, 2),
            // Between `\r` and `\n`: still on the line.
            at(1, 3),
            at(2, 0),
            at(2, 1),
            at(3, 0),
            at(3, 1),
            at(3, 2),
            at(3, 3),
            at(3, 4),
            at(3, 4),
        ];
        assert_eq!(positions, expected);
        assert_eq!(at(2, 7).json(), json!({"line": 2, "character": 7}));
        // A `\r` at the very end is a break.
        assert_eq!(Doc::new("x\r").position(2), at(1, 0));
    }

    #[test]
    fn changes_apply_in_utf16_offsets_and_answer_their_range_before() {
        let mut doc = Doc::new("é😀\nxyz");
        assert_eq!(doc.apply(&change(3, 3, "!")), Ok((at(0, 3), at(0, 3))));
        assert_eq!(doc.text(), "é😀!\nxyz");
        assert_eq!(doc.apply(&change(1, 7, "")), Ok((at(0, 1), at(1, 2))));
        assert_eq!(doc.text(), "éz");
        assert_eq!(doc.apply(&change(2, 2, "ab")), Ok((at(0, 2), at(0, 2))));
        assert_eq!(doc.text(), "ézab");
    }

    #[test]
    fn a_change_outside_the_text_or_past_the_limit_changes_nothing() {
        let mut doc = Doc::new("abc");
        let outside = doc.apply(&change(2, 4, "x")).unwrap_err();
        assert_eq!(outside, "a change from 2 to 4 in a text of 3");
        assert!(doc.apply(&change(2, 1, "x")).is_err());
        let most = "x".repeat(CODE_TEXT_LIMIT - 3);
        assert!(doc.apply(&change(3, 3, &most)).is_ok());
        assert_eq!(doc.text().len(), CODE_TEXT_LIMIT);
        let err = doc.apply(&change(0, 0, "y")).unwrap_err();
        assert_eq!(err, "the text grew past 1 MiB");
        // Replacing keeps it within.
        assert!(doc.apply(&change(0, 1, "y")).is_ok());
        assert!(doc.text().starts_with('y'));
    }
}

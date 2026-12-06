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
        position_in(&starts(&self.units), at.min(self.units.len()))
    }

    /// The offset of `position`; `None` past its line (its break) or the text.
    pub fn offset(&self, position: Position) -> Option<usize> {
        let starts = starts(&self.units);
        let line = usize::try_from(position.line).ok()?;
        let start = *starts.get(line)?;
        // A line ends where the next starts (its break included); the last one at the end.
        let end = starts
            .get(line + 1)
            .copied()
            .unwrap_or(self.units.len() + 1);
        let at = start + usize::try_from(position.character).ok()?;
        (at < end).then_some(at)
    }

    /// Applies `changes` in order, each on the text the one before left; their LSP ranges, each
    /// in the text before it. Refused at the first that is outside the text or would take it
    /// past [`CODE_TEXT_LIMIT`] units (the text is then the one before it). The lines are
    /// counted once for changes that come from the end of the text to its start (the editor's
    /// order), again only for one that reaches the part already changed.
    pub fn apply_all(
        &mut self,
        changes: &[CodeChange],
    ) -> Result<Vec<(Position, Position)>, String> {
        let mut lines = starts(&self.units);
        // The offsets below it are still the text `lines` was counted on (all at first).
        let mut clean: Option<usize> = None;
        let mut ranges = Vec::with_capacity(changes.len());
        for change in changes {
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
            // The unit at `to` decides whether a `\r` before it breaks a line.
            if clean.is_some_and(|clean| to >= clean) {
                lines = starts(&self.units);
            }
            ranges.push((position_in(&lines, from), position_in(&lines, to)));
            self.units.splice(from..to, text);
            clean = Some(from);
        }
        Ok(ranges)
    }
}

/// Where each line of `units` starts: after `\n`, `\r\n` (one break, at its `\n`) or a lone
/// `\r`.
fn starts(units: &[u16]) -> Vec<usize> {
    let (cr, lf) = (u16::from(b'\r'), u16::from(b'\n'));
    let mut starts = vec![0];
    for (i, &unit) in units.iter().enumerate() {
        if unit == lf || (unit == cr && units.get(i + 1) != Some(&lf)) {
            starts.push(i + 1);
        }
    }
    starts
}

/// The position of the offset `at`, its lines starting at `starts`.
fn position_in(starts: &[usize], at: usize) -> Position {
    let line = starts.partition_point(|&start| start <= at) - 1;
    Position {
        line: u32::try_from(line).unwrap_or(u32::MAX),
        character: u32::try_from(at - starts[line]).unwrap_or(u32::MAX),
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

    fn apply(doc: &mut Doc, change: CodeChange) -> Result<(Position, Position), String> {
        doc.apply_all(&[change]).map(|ranges| ranges[0])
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
        assert_eq!(apply(&mut doc, change(3, 3, "!")), Ok((at(0, 3), at(0, 3))));
        assert_eq!(doc.text(), "é😀!\nxyz");
        assert_eq!(apply(&mut doc, change(1, 7, "")), Ok((at(0, 1), at(1, 2))));
        assert_eq!(doc.text(), "éz");
        assert_eq!(
            apply(&mut doc, change(2, 2, "ab")),
            Ok((at(0, 2), at(0, 2)))
        );
        assert_eq!(doc.text(), "ézab");
    }

    #[test]
    fn a_change_outside_the_text_or_past_the_limit_changes_nothing() {
        let mut doc = Doc::new("abc");
        let outside = apply(&mut doc, change(2, 4, "x")).unwrap_err();
        assert_eq!(outside, "a change from 2 to 4 in a text of 3");
        assert!(apply(&mut doc, change(2, 1, "x")).is_err());
        let most = "x".repeat(CODE_TEXT_LIMIT - 3);
        assert!(apply(&mut doc, change(3, 3, &most)).is_ok());
        assert_eq!(doc.text().len(), CODE_TEXT_LIMIT);
        let err = apply(&mut doc, change(0, 0, "y")).unwrap_err();
        assert_eq!(err, "the text grew past 1 MiB");
        // Replacing keeps it within.
        assert!(apply(&mut doc, change(0, 1, "y")).is_ok());
        assert!(doc.text().starts_with('y'));
    }

    #[test]
    fn changes_in_any_order_get_the_ranges_of_the_text_they_apply_to() {
        // From the end to the start, the second reaching the first's `\r\n`: its `\r` is
        // then a break of its own.
        let mut doc = Doc::new("a\r\nb");
        let ranges = doc.apply_all(&[change(2, 3, "x"), change(2, 2, "y")]);
        assert_eq!(ranges, Ok(vec![(at(0, 2), at(1, 0)), (at(1, 0), at(1, 0))]));
        assert_eq!(doc.text(), "a\ryxb");
        // From the start on: each counted on the text the one before left.
        let mut doc = Doc::new("a\nb\nc");
        let ranges = doc.apply_all(&[change(0, 0, "x\n"), change(4, 5, "B")]);
        assert_eq!(ranges, Ok(vec![(at(0, 0), at(0, 0)), (at(2, 0), at(2, 1))]));
        assert_eq!(doc.text(), "x\na\nB\nc");
        // The first that does not fit refuses them, the ones before applied.
        let refused = doc.apply_all(&[change(0, 1, "y"), change(0, 99, "")]);
        assert_eq!(
            refused,
            Err("a change from 0 to 99 in a text of 7".to_owned())
        );
        assert_eq!(doc.text(), "y\na\nB\nc");
    }

    #[test]
    fn a_thousand_changes_to_a_mebibyte_take_one_count_of_its_lines() {
        let line = "x".repeat(63) + "\n";
        let mut doc = Doc::new(&line.repeat(16_000));
        // The editor's order: from the end of the text to its start.
        let changes: Vec<CodeChange> = (0..1000u32)
            .rev()
            .map(|i| change(i * 1000, i * 1000 + 1, "y"))
            .collect();
        let start = std::time::Instant::now();
        let ranges = doc.apply_all(&changes).unwrap();
        assert!(
            start.elapsed() < std::time::Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
        assert_eq!(ranges[0].0, at(999 * 1000 / 64, 999 * 1000 % 64));
        assert_eq!(ranges[999].0, at(0, 0));
    }

    #[test]
    fn a_position_is_its_offset_again_within_its_line() {
        let doc = Doc::new("ab\r\nc😀\rd");
        for i in 0..=doc.units.len() {
            assert_eq!(doc.offset(doc.position(i)), Some(i), "{i}");
        }
        assert_eq!(doc.offset(at(0, 4)), None);
        assert_eq!(doc.offset(at(2, 1)), Some(9));
        assert_eq!(doc.offset(at(2, 2)), None);
        assert_eq!(doc.offset(at(3, 0)), None);
    }
}

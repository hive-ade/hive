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

    /// The text's length, in UTF-16 units.
    pub fn units(&self) -> usize {
        self.units.len()
    }

    /// The text before the offset `at` (at most the text's length), in UTF-16 units (31.5: the
    /// word typed there, a trigger character).
    pub fn before(&self, at: usize) -> &[u16] {
        &self.units[..at.min(self.units.len())]
    }

    /// The offset of `position`; `None` past its line (its break) or the text.
    pub fn offset(&self, position: Position) -> Option<usize> {
        self.offsets(&[position]).pop().flatten()
    }

    /// The offset of each of `positions`, as [`Doc::offset`] gives it, the lines counted once
    /// for all of them (a server's answer may hold a thousand).
    pub fn offsets(&self, positions: &[Position]) -> Vec<Option<usize>> {
        let starts = starts(&self.units);
        let offset = |position: &Position| {
            let line = usize::try_from(position.line).ok()?;
            let start = *starts.get(line)?;
            // A line ends where the next starts (its break included); the last one at the end.
            let end = starts
                .get(line + 1)
                .copied()
                .unwrap_or(self.units.len() + 1);
            let at = start + usize::try_from(position.character).ok()?;
            (at < end).then_some(at)
        };
        positions.iter().map(offset).collect()
    }

    /// Its lines as LSP counts them, each without its break (30.3: a reference's line).
    pub fn lines(&self) -> Vec<&[u16]> {
        let starts = starts(&self.units);
        let ends = starts.iter().skip(1).map(|&next| {
            // Before its break: `\n`, `\r\n` or `\r`.
            let crlf =
                next >= 2 && self.units[next - 2..next] == [u16::from(b'\r'), u16::from(b'\n')];
            next - if crlf { 2 } else { 1 }
        });
        let ends = ends.chain(std::iter::once(self.units.len()));
        starts
            .iter()
            .zip(ends)
            .map(|(&start, end)| &self.units[start..end])
            .collect()
    }

    /// Applies `changes` in order, each on the text the one before left; their LSP ranges, each
    /// in the text before it. Refused at the first that is outside the text or would take it
    /// past [`CODE_TEXT_LIMIT`] units (the text is then the one before it). The lines are
    /// counted once, then each change moves the line starts after it and counts its own.
    pub fn apply_all(
        &mut self,
        changes: &[CodeChange],
    ) -> Result<Vec<(Position, Position)>, String> {
        let mut lines = starts(&self.units);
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
            ranges.push((position_in(&lines, from), position_in(&lines, to)));
            let added = text.len();
            self.units.splice(from..to, text);
            moved(&mut lines, &self.units, (from, to), added);
        }
        Ok(ranges)
    }
}

/// Whether the unit at `i` ends a line: a `\n`, or a `\r` not before one (`\r\n` is one break,
/// at its `\n`).
fn breaks(units: &[u16], i: usize) -> bool {
    let (cr, lf) = (u16::from(b'\r'), u16::from(b'\n'));
    units[i] == lf || (units[i] == cr && units.get(i + 1) != Some(&lf))
}

/// Where each line of `units` starts.
fn starts(units: &[u16]) -> Vec<usize> {
    let after = (0..units.len())
        .filter(|&i| breaks(units, i))
        .map(|i| i + 1);
    std::iter::once(0).chain(after).collect()
}

/// `lines` (the line starts before the units `from..to` became `added` units of `units`) made
/// those of `units`: the units changed are counted again, and the unit before them (whether a
/// `\r` breaks depends on what follows it); the starts after them move by the change.
fn moved(lines: &mut Vec<usize>, units: &[u16], (from, to): (usize, usize), added: usize) {
    let before = from.saturating_sub(1);
    let first = lines.partition_point(|&start| start <= before);
    let last = lines.partition_point(|&start| start <= to);
    let counted = (before..from + added)
        .filter(|&i| breaks(units, i))
        .map(|i| i + 1);
    let after = lines[last..].iter().map(|&start| start - to + from + added);
    let tail: Vec<usize> = counted.chain(after).collect();
    lines.truncate(first);
    lines.extend(tail);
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
    fn lines_are_the_positions_lines_without_their_breaks() {
        let text = |units: &[u16]| String::from_utf16(units).unwrap();
        let doc = Doc::new("a\nbc\r\nd\re😀f\r\r\n\n");
        let lines: Vec<String> = doc.lines().into_iter().map(text).collect();
        assert_eq!(lines, ["a", "bc", "d", "e😀f", "", "", ""]);
        assert_eq!(Doc::new("").lines(), [&[] as &[u16]]);
        assert_eq!(Doc::new("\r\n").lines().len(), 2);
        assert_eq!((doc.position(12), doc.position(13)), (at(3, 4), at(4, 0)));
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
    fn positions_become_offsets_within_their_line_and_the_text() {
        let doc = Doc::new("ab\n😀c\nd");
        let positions = [
            at(0, 1),
            at(1, 2),
            // A line's break is on it; past it, or past the text, is nothing.
            at(1, 3),
            at(1, 4),
            at(0, 9),
            at(1, u32::MAX),
            // The last line ends with the text.
            at(2, 1),
            at(2, 2),
            at(3, 0),
            at(u32::MAX, u32::MAX),
        ];
        let some = |at: usize| Some(at);
        let expected = [
            some(1),
            some(5),
            some(6),
            None,
            None,
            None,
            some(8),
            None,
            None,
            None,
        ];
        assert_eq!(doc.offsets(&positions), expected);
        assert_eq!(Doc::new("").offsets(&[at(0, 0), at(0, 1)]), [Some(0), None]);
        assert_eq!(doc.offsets(&[]), []);
    }

    #[test]
    fn offsets_are_each_offset_for_any_position() {
        let doc = Doc::new("a\r\nbé\rc😀\n\nd\n");
        // A scan of the text for each position, written apart from `offsets`: the line's
        // start and the unit after its break (the text's end plus one for the last).
        let naive = |p: Position| -> Option<usize> {
            let units = &doc.units;
            let starts_at = |line: u32| {
                let ends = (0..units.len()).filter(|&i| breaks(units, i));
                let mut starts = std::iter::once(0).chain(ends.map(|i| i + 1));
                starts.nth(line as usize)
            };
            let start = starts_at(p.line)?;
            let end = starts_at(p.line + 1).unwrap_or(units.len() + 1);
            let at = start + p.character as usize;
            (at < end).then_some(at)
        };
        let mut seed = 11;
        let positions: Vec<Position> = (0..2000)
            .map(|_| {
                let line = u32::try_from(next(&mut seed) % 8).unwrap();
                at(line, u32::try_from(next(&mut seed) % 9).unwrap())
            })
            .collect();
        let one: Vec<Option<usize>> = positions.iter().map(|&p| naive(p)).collect();
        assert_eq!(doc.offsets(&positions), one);
        let each: Vec<Option<usize>> = positions.iter().map(|&p| doc.offset(p)).collect();
        assert_eq!(each, one);
        assert!(one.iter().any(Option::is_some) && one.iter().any(Option::is_none));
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

    /// A mebibyte of text in long lines, and a thousand one-unit changes to it: from the end of
    /// the text to its start (the editor's order), then from its start on.
    fn thousand_changes() -> (String, [Vec<CodeChange>; 2]) {
        let text = ("x".repeat(1023) + "\n").repeat(1000);
        let down = (0..1000u32)
            .rev()
            .map(|i| change(i * 1000, i * 1000 + 1, "y"));
        let up = (0..1000u32).map(|i| change(i * 1000, i * 1000 + 1, "y\n"));
        (text, [down.collect(), up.collect()])
    }

    #[test]
    fn a_thousand_changes_in_either_order_answer_their_ranges() {
        let (text, [down, up]) = thousand_changes();
        let ranges = Doc::new(&text).apply_all(&down).unwrap();
        assert_eq!(ranges[0].0, at(999_000 / 1024, 999_000 % 1024));
        assert_eq!(ranges[999], (at(0, 0), at(0, 1)));
        let ranges = Doc::new(&text).apply_all(&up).unwrap();
        assert_eq!(ranges[0], (at(0, 0), at(0, 1)));
        // The last one, on the text the 999 before it left (each a line longer).
        let mut before = Doc::new(&text);
        before.apply_all(&up[..999]).unwrap();
        let last = (before.position(999_000), before.position(999_001));
        assert_eq!(ranges[999], last);
        // The 999 breaks put in before it, and 973 of the text's own.
        assert_eq!(last.0.line, 999 + 973);
    }

    #[test]
    fn a_thousand_changes_cost_far_less_than_a_count_of_the_text_each() {
        // Against one count of the whole text, timed alike (best of three, interleaved), so a
        // loaded machine slows both: a count per change would take some 2,000 of them.
        let (text, [down, up]) = thousand_changes();
        let doc = Doc::new(&text);
        let fastest = |times: &mut Vec<std::time::Duration>| times.iter().min().copied().unwrap();
        let (mut count, mut changes) = (Vec::new(), Vec::new());
        for _ in 0..3 {
            let start = std::time::Instant::now();
            assert_eq!(doc.position(doc.units.len()).line, 1000);
            count.push(start.elapsed());
            for batch in [&down, &up] {
                let mut doc = doc.clone();
                let start = std::time::Instant::now();
                doc.apply_all(batch).unwrap();
                changes.push(start.elapsed());
            }
        }
        let (count, changes) = (fastest(&mut count), fastest(&mut changes));
        assert!(
            changes < count * 200,
            "{changes:?} against {count:?} for a count"
        );
    }

    #[test]
    fn offsets_are_each_positions_offset() {
        let doc = Doc::new("a\r\nbé😀\rc\n\nd");
        let mut seed = 11;
        let random = |seed: &mut u64| u32::try_from(next(seed) % 8).unwrap();
        let positions: Vec<Position> = (0..500)
            .map(|_| at(random(&mut seed), random(&mut seed)))
            .chain([at(u32::MAX, 0), at(0, u32::MAX)])
            .collect();
        let each: Vec<Option<usize>> = positions.iter().map(|&p| doc.offset(p)).collect();
        assert_eq!(doc.offsets(&positions), each);
        assert!(each.iter().any(Option::is_some) && each.iter().any(Option::is_none));
        assert_eq!(doc.offset(at(1, 1)), Some(4));
        assert_eq!(doc.offsets(&[]), vec![]);
    }

    #[test]
    fn a_thousand_offsets_cost_far_less_than_a_count_of_the_text_each() {
        // Against one count of the whole text, timed alike (best of three, interleaved), so a
        // loaded machine slows both: a count per position would take some 1,000 of them.
        let (text, _) = thousand_changes();
        let doc = Doc::new(&text);
        let positions: Vec<Position> = (0..1000).map(|i| at(i, 5)).collect();
        let fastest = |times: &mut Vec<std::time::Duration>| times.iter().min().copied().unwrap();
        let (mut count, mut offsets) = (Vec::new(), Vec::new());
        for _ in 0..3 {
            let start = std::time::Instant::now();
            assert_eq!(doc.position(doc.units.len()).line, 1000);
            count.push(start.elapsed());
            let start = std::time::Instant::now();
            assert_eq!(doc.offsets(&positions)[999], Some(999 * 1024 + 5));
            offsets.push(start.elapsed());
        }
        let (count, offsets) = (fastest(&mut count), fastest(&mut offsets));
        assert!(
            offsets < count * 50,
            "{offsets:?} against {count:?} for a count"
        );
    }

    /// A number from `seed`, the next seed with it (a fixed sequence, the same every run).
    fn next(seed: &mut u64) -> usize {
        *seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        usize::try_from(*seed >> 33).unwrap()
    }

    #[test]
    fn the_lines_moved_by_each_change_are_those_counted_anew() {
        let pieces = ["a", "\n", "\r", "\r\n", "é😀", ""];
        let mut seed = 7;
        for _ in 0..200 {
            let mut doc = Doc::new("a\r\nb\rc\n\nd");
            let mut fresh = doc.clone();
            let changes: Vec<CodeChange> = (0..20)
                .map(|_| {
                    let len = fresh.units.len();
                    let from = next(&mut seed) % (len + 1);
                    let to = from + next(&mut seed) % (len - from + 1);
                    let text = pieces[next(&mut seed) % pieces.len()].repeat(next(&mut seed) % 3);
                    let c = change(from as u32, to as u32, &text);
                    // The reference: each change on a text counted from scratch.
                    let expected = (fresh.position(from), fresh.position(to));
                    assert_eq!(apply(&mut fresh, c.clone()), Ok(expected));
                    c
                })
                .collect();
            let ranges = doc.apply_all(&changes).unwrap();
            let expected: Vec<(Position, Position)> = {
                let mut again = Doc::new("a\r\nb\rc\n\nd");
                changes
                    .iter()
                    .map(|c| {
                        let range = (
                            again.position(c.from as usize),
                            again.position(c.to as usize),
                        );
                        again
                            .units
                            .splice(c.from as usize..c.to as usize, c.text.encode_utf16());
                        range
                    })
                    .collect()
            };
            assert_eq!(ranges, expected);
            assert_eq!(doc, fresh);
        }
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

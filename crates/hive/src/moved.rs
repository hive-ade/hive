//! Code that moved (37.16, idea 23): blocks of lines a worktree's changes removed from one place
//! and added at another, in the same file or in another of them.
//!
//! A pure function of the files' texts, no I/O. The rule a block follows, checked line by line and
//! never by a hash:
//!
//! 1. Its lines are, in order and without a gap, removed on one side and added on the other: a copy
//!    whose original stayed did not move.
//! 2. Each line is the same on both sides, spaces around it aside; [`Block::changed`] says when
//!    those spaces are not the same (the block was indented anew on the way).
//! 3. It has at least [`LEAST_LINES`] lines that are not blank and [`LEAST_LETTERS`] letters or
//!    digits, and neither starts nor ends with a blank line.
//! 4. A line is in one block at most, on each side: one source, one target. The longest block goes
//!    first; of the same length, the one that moved least far (the same file, then the same
//!    folder); then by path and line.
//! 5. Lines that stand on both sides of one hunk are still where they were: they start no block.
//!    The line diff leaves such ones in a stretch of a file with too many edits.
//!
//! What is claimed is what this can tell: a text that stands in more than [`COPIES`] places is no
//! one's move unless something beside it says which.
//!
//! The service that owns the terminals runs it on what a repository holds, so past its bounds it
//! computes nothing and says so. Time is `O(n log n)` of the lines, but for the line diff's own
//! bound (`anchor::MAX_EDITS`), and memory is linear.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::ops::Range;

use crate::anchor;

pub mod read;

/// The most files looked at.
pub const FILES: usize = 200;
/// The most lines of them, both sides together.
pub const LINES: usize = 500_000;
/// The most lines removed or added in them.
pub const CHANGED: usize = 50_000;
/// The fewest lines, blank ones aside, that are a block.
pub const LEAST_LINES: usize = 3;
/// The fewest letters or digits in one, as `git diff --color-moved` asks: `});`, `}` and
/// `return;` are in every file.
pub const LEAST_LETTERS: u32 = 20;
/// The most places, on each side, three lines in a row may stand in to start a block.
pub const COPIES: usize = 16;

/// Why nothing was computed.
pub const TOO_MANY_FILES: &str = "more than 200 changed files";
pub const TOO_MANY_LINES: &str = "too many lines in the changed files";
pub const TOO_MANY_CHANGED: &str = "more than 50,000 changed lines";

/// A changed file: its path now and its text on each side, empty where it is not.
#[derive(Debug, Clone, Copy)]
pub struct Texts<'a> {
    pub path: &'a str,
    pub old: &'a [u8],
    pub new: &'a [u8],
}

/// A line of one of the files given: its index there, and the line's (0-based).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub file: usize,
    pub line: usize,
}

/// A block that moved: its first line on the old side of one file and on the new side of another
/// (or the same).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    pub from: Place,
    pub to: Place,
    pub lines: usize,
    /// Its indentation, or other space around a line, is not the same at both ends.
    pub changed: bool,
}

/// The blocks that moved between `files`, by the path and the line they left: the same whatever
/// order the files come in (their paths are not repeated). Past a bound, why there are none.
pub fn find(files: &[Texts<'_>]) -> Result<Vec<Block>, &'static str> {
    counted(files).map(|(blocks, _)| blocks)
}

/// [`find`], with how many steps it took after the line diffs.
fn counted(files: &[Texts<'_>]) -> Result<(Vec<Block>, usize), &'static str> {
    if files.len() > FILES {
        return Err(TOO_MANY_FILES);
    }
    let count = |text: &[u8]| text.iter().filter(|&&b| b == b'\n').count() + 1;
    let lines: usize = files.iter().map(|f| count(f.old) + count(f.new)).sum();
    if lines > LINES {
        return Err(TOO_MANY_LINES);
    }
    // By path from here on, so what is found does not depend on the order given.
    let mut order: Vec<usize> = (0..files.len()).collect();
    order.sort_unstable_by_key(|&i| files[i].path);
    let mut known = Known::new();
    let (mut old, mut new) = (Vec::new(), Vec::new());
    for file in order {
        let Texts {
            old: was, new: now, ..
        } = files[file];
        let (was, now) = (known.lines(was), known.lines(now));
        let kept = unchanged(&ids(&was), &ids(&now));
        old.extend(changed(file, &was, kept.iter().map(|pair| pair.0)));
        new.extend(changed(file, &now, kept.iter().map(|pair| pair.1)));
        if old.len() + new.len() > CHANGED {
            return Err(TOO_MANY_CHANGED);
        }
    }
    let (seeds, looked) = seeds(&old, &new);
    let runs = runs(&old, &new, &seeds);
    let long: usize = runs.iter().map(|run| run.len).sum();
    let blocks = settled(files, &known, (&old, &new), runs);
    Ok((blocks, looked + seeds.len() + long))
}

/// A line's text without the spaces around it, as a number: the same for the same text.
type Id = u64;

/// The texts of lines seen, each with its [`Id`]. The map's hash is seeded, so no file can make
/// its lines collide.
struct Known<'a> {
    ids: HashMap<&'a [u8], Id>,
    /// The letters and digits of each, by its id.
    letters: Vec<u32>,
}

/// The id of a blank line.
const BLANK: Id = 0;

impl<'a> Known<'a> {
    fn new() -> Self {
        Self {
            ids: HashMap::from([(&b""[..], BLANK)]),
            letters: vec![0],
        }
    }

    /// The lines of `text`, each without its end (`\n` or `\r\n`), with its id.
    fn lines(&mut self, text: &'a [u8]) -> Vec<(Id, &'a [u8])> {
        if text.is_empty() {
            return Vec::new();
        }
        let body = text.strip_suffix(b"\n").unwrap_or(text);
        let lines = body.split(|&b| b == b'\n').map(|line| {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            let words = line.trim_ascii();
            let next = self.letters.len() as Id;
            let id = *self.ids.entry(words).or_insert(next);
            if id == next {
                // A character past ASCII counts as its bytes: it is seldom a sign.
                let letter = |b: &&u8| b.is_ascii_alphanumeric() || !b.is_ascii();
                self.letters
                    .push(words.iter().filter(letter).count() as u32);
            }
            (id, line)
        });
        lines.collect()
    }
}

fn ids(lines: &[(Id, &[u8])]) -> Vec<Id> {
    lines.iter().map(|(id, _)| *id).collect()
}

/// A line removed, or one added.
struct Line<'a> {
    id: Id,
    text: &'a [u8],
    at: Place,
    /// How many unchanged lines of its file come before it: the same for a removed line and an
    /// added one that stand in one hunk.
    hunk: usize,
}

/// The lines of `file` that are not among those `kept` on this side, in order.
fn changed<'a>(
    file: usize,
    lines: &[(Id, &'a [u8])],
    kept: impl Iterator<Item = usize>,
) -> Vec<Line<'a>> {
    let mut changed = vec![true; lines.len()];
    kept.for_each(|line| changed[line] = false);
    whole(&ids(lines), &mut changed);
    let mut hunk = 0;
    let mut out = Vec::new();
    for (line, &(id, text)) in lines.iter().enumerate() {
        if changed[line] {
            let at = Place { file, line };
            out.push(Line { id, text, at, hunk });
        } else {
            hunk += 1;
        }
    }
    out
}

/// Slides each hunk of `changed` lines to where it holds whole blocks. A function put after
/// another reads as well as its text with the `}` before it and without its own, and the diff
/// takes either: of the places a hunk may be, the one that starts and ends by a blank line or
/// the file's end, the last of them.
fn whole(lines: &[Id], changed: &mut [bool]) {
    let marked: Vec<usize> = (0..lines.len()).filter(|&i| changed[i]).collect();
    let apart = |at: usize| {
        let blank = |line: Option<&Id>| line.is_none_or(|&id| id == BLANK);
        blank(lines[..at].last()) || blank(lines.get(at))
    };
    for hunk in marked.chunk_by(|a, b| a + 1 == *b) {
        let (start, end) = (hunk[0], hunk[0] + hunk.len());
        // Up while the line before it is its last one, down while the one after is its first.
        let up = (1..=start).take_while(|by| {
            let (before, last) = (start - by, end - by);
            !changed[before] && lines[before] == lines[last]
        });
        let down = (0..lines.len() - end).take_while(|by| {
            let (first, after) = (start + by, end + by);
            !changed[after] && lines[first] == lines[after]
        });
        let places = start - up.count()..=start + down.count();
        let ends = |at: &usize| u8::from(apart(*at)) + u8::from(apart(at + hunk.len()));
        let best = places.max_by_key(ends).unwrap_or(start);
        changed[start..end].fill(false);
        changed[best..best + hunk.len()].fill(true);
    }
}

/// The lines that did not change, `(old, new)` in order: the line diff's, then, where it gave up
/// ([`anchor::MAX_EDITS`]), what the lines that are only once on each side tell. Without these a
/// file mostly rewritten would have its own unchanged lines taken for moved ones.
fn unchanged(old: &[Id], new: &[Id]) -> Vec<(usize, usize)> {
    let mut kept = matched(old, new);
    let mut more = Vec::new();
    for (a, b) in gaps(&kept, old.len(), new.len()) {
        let (old, new) = (&old[a.clone()], &new[b.clone()]);
        let mut add = |pairs: &[(usize, usize)], (x, y): (usize, usize)| {
            more.extend(
                pairs
                    .iter()
                    .map(|(i, j)| (a.start + x + i, b.start + y + j)),
            );
        };
        let anchors = once(old, new);
        add(&anchors, (0, 0));
        // None when the diff did not give up: it leaves no line of a gap on both sides.
        if !anchors.is_empty() {
            for (x, y) in gaps(&anchors, old.len(), new.len()) {
                let start = (x.start, y.start);
                add(&matched(&old[x], &new[y]), start);
            }
        }
    }
    kept.extend(more);
    kept.sort_unstable();
    kept
}

/// The line diff's unchanged lines.
fn matched(old: &[Id], new: &[Id]) -> Vec<(usize, usize)> {
    let map = anchor::diff(old, new);
    (0..old.len())
        .filter_map(|line| Some((line, map.line(line)?)))
        .collect()
}

/// What is between the pairs `kept`, in order, of two lists of `old` and `new` lines, where both
/// have some.
fn gaps(kept: &[(usize, usize)], old: usize, new: usize) -> Vec<(Range<usize>, Range<usize>)> {
    let mut from = (0, 0);
    let mut out = Vec::new();
    for &(a, b) in kept.iter().chain([&(old, new)]) {
        if from.0 < a && from.1 < b {
            out.push((from.0..a, from.1..b));
        }
        from = (a + 1, b + 1);
    }
    out
}

/// The lines that are once in `old` and once in `new`, the most of them that keep their order: the
/// anchors of a patience diff.
fn once(old: &[Id], new: &[Id]) -> Vec<(usize, usize)> {
    let mut places: HashMap<Id, [(usize, usize); 2]> = HashMap::new();
    for (side, lines) in [old, new].into_iter().enumerate() {
        for (line, &id) in lines.iter().enumerate() {
            let (times, at) = &mut places.entry(id).or_default()[side];
            (*times, *at) = (*times + 1, line);
        }
    }
    let both = places.into_values().filter_map(|[a, b]| match (a, b) {
        ((1, a), (1, b)) => Some((a, b)),
        _ => None,
    });
    let mut both: Vec<(usize, usize)> = both.collect();
    both.sort_unstable();
    // The longest increasing run of the new lines (no two the same): of each length, the pair that
    // ends lowest.
    let mut ends: Vec<usize> = Vec::new();
    let mut before = vec![None; both.len()];
    for (i, pair) in both.iter().enumerate() {
        let len = ends.binary_search_by_key(&pair.1, |&end| both[end].1);
        let len = len.unwrap_or_else(|place| place);
        before[i] = len.checked_sub(1).map(|shorter| ends[shorter]);
        match ends.get_mut(len) {
            Some(end) => *end = i,
            None => ends.push(i),
        }
    }
    let last = ends.last().copied();
    let mut out: Vec<_> = std::iter::successors(last, |&i| before[i])
        .map(|i| both[i])
        .collect();
    out.reverse();
    out
}

/// Whether the line after `lines[i]` is the one after it in its file too.
fn joined(lines: &[Line<'_>], i: usize) -> bool {
    lines.get(i + 1).is_some_and(|next| {
        let (at, next) = (lines[i].at, next.at);
        (at.file, at.line + 1) == (next.file, next.line)
    })
}

/// Lines `old` and on of the removed ones, and `new` and on of the added ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Pair {
    /// How much further the added line is in its list than the removed one is in its own: pairs
    /// of one block have the same.
    apart: isize,
    old: usize,
}

impl Pair {
    /// The added line, in its list.
    fn added(&self) -> usize {
        self.old.wrapping_add_signed(self.apart)
    }
}

/// Every three lines in a row that are both removed and added, in at most [`COPIES`] places each,
/// a pair for each two of the places: so at most [`COPIES`] pairs a line. None for a place whose
/// hunk has them on its other side too. Also how many it looked at.
fn seeds(old: &[Line<'_>], new: &[Line<'_>]) -> (Vec<Pair>, usize) {
    let mut windows: Vec<([Id; 3], bool, usize)> = Vec::new();
    for (added, lines) in [(false, old), (true, new)] {
        for i in 0..lines.len() {
            if joined(lines, i) && joined(lines, i + 1) {
                let ids = [lines[i].id, lines[i + 1].id, lines[i + 2].id];
                windows.push((ids, added, i));
            }
        }
    }
    windows.sort_unstable();
    let mut pairs = Vec::new();
    let mut looked = windows.len();
    for same in windows.chunk_by(|a, b| a.0 == b.0) {
        let (removed, added) = same.split_at(same.partition_point(|window| !window.1));
        if removed.len() > COPIES || added.len() > COPIES {
            continue;
        }
        looked += removed.len() * added.len();
        let hunk = |line: &Line<'_>| (line.at.file, line.hunk);
        let left: Vec<_> = removed.iter().map(|&(.., i)| (hunk(&old[i]), i)).collect();
        let came: Vec<_> = added.iter().map(|&(.., i)| (hunk(&new[i]), i)).collect();
        let stays = |hunk, others: &[((usize, usize), usize)]| others.iter().any(|o| o.0 == hunk);
        for &(_, from) in left.iter().filter(|(at, _)| !stays(*at, &came)) {
            for &(_, to) in came.iter().filter(|(at, _)| !stays(*at, &left)) {
                let apart = to as isize - from as isize;
                pairs.push(Pair { apart, old: from });
            }
        }
    }
    pairs.sort_unstable();
    (pairs, looked)
}

/// Lines in a row that are the same, removed from one place and added at another: as many as
/// there are.
#[derive(Debug, Clone, Copy)]
struct Run {
    from: Pair,
    len: usize,
}

/// The run around each of `seeds`, in their order, once.
fn runs(old: &[Line<'_>], new: &[Line<'_>], seeds: &[Pair]) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for seed in seeds {
        // In the run before: one run holds every seed of it, since it goes as far as it can.
        let last = runs
            .last()
            .map(|run| (run.from.apart, run.from.old + run.len));
        if last.is_some_and(|(apart, end)| apart == seed.apart && seed.old < end) {
            continue;
        }
        let (a, b) = (seed.old, seed.added());
        let after = (a + 3..old.len()).zip(b + 3..new.len());
        let after = after.take_while(|&(a, b)| {
            joined(old, a - 1) && joined(new, b - 1) && old[a].id == new[b].id
        });
        let before = (0..a).rev().zip((0..b).rev());
        let before = before
            .take_while(|&(a, b)| joined(old, a) && joined(new, b) && old[a].id == new[b].id)
            .count();
        let from = Pair {
            old: a - before,
            ..*seed
        };
        let len = before + 3 + after.count();
        runs.push(Run { from, len });
    }
    runs
}

/// The blocks of `runs`: each line in one at most, the longest run first, then the nearest.
fn settled(
    files: &[Texts<'_>],
    known: &Known<'_>,
    (old, new): (&[Line<'_>], &[Line<'_>]),
    mut runs: Vec<Run>,
) -> Vec<Block> {
    let folder = |file: usize| files[file].path.rsplit_once('/').map(|(folder, _)| folder);
    let far = |run: &Run| {
        let (from, to) = (old[run.from.old].at, new[run.from.added()].at);
        let place = if from.file == to.file {
            0
        } else {
            1 + u8::from(folder(from.file) != folder(to.file))
        };
        (place, from.line.abs_diff(to.line))
    };
    // The places in the lists last: they are in the paths' and the lines' order.
    runs.sort_by_cached_key(|run| (Reverse(run.len), far(run), run.from.old, run.from.added()));
    let mut taken = (vec![false; old.len()], vec![false; new.len()]);
    let mut blocks = Vec::new();
    for run in runs {
        let (from, to) = (run.from.old, run.from.added());
        let free = |i: &usize| !taken.0[from + i] && !taken.1[to + i];
        // What is left of it, in pieces.
        let left: Vec<usize> = (0..run.len).filter(free).collect();
        for piece in left.chunk_by(|a, b| a + 1 == *b) {
            let piece = piece[0]..piece[0] + piece.len();
            let Some(piece) = worth(known, &old[from..], piece) else {
                continue;
            };
            let same = |i: usize| old[from + i].text == new[to + i].text;
            blocks.push((
                from + piece.start,
                Block {
                    from: old[from + piece.start].at,
                    to: new[to + piece.start].at,
                    lines: piece.len(),
                    changed: !piece.clone().all(same),
                },
            ));
            taken.0[from + piece.start..from + piece.end].fill(true);
            taken.1[to + piece.start..to + piece.end].fill(true);
        }
    }
    blocks.sort_unstable_by_key(|(from, _)| *from);
    blocks.into_iter().map(|(_, block)| block).collect()
}

/// `piece` of `lines` without the blank lines at its ends, when there is enough in it to say it
/// moved.
fn worth(known: &Known<'_>, lines: &[Line<'_>], piece: Range<usize>) -> Option<Range<usize>> {
    let solid: Vec<usize> = piece.filter(|&i| lines[i].id != BLANK).collect();
    let letters: u32 = solid
        .iter()
        .map(|&i| known.letters[lines[i].id as usize])
        .sum();
    let enough = solid.len() >= LEAST_LINES && letters >= LEAST_LETTERS;
    enough.then(|| solid[0]..solid[solid.len() - 1] + 1)
}

#[cfg(test)]
mod tests;
